// ============================================================================
// File: talkos-core/src/testing.rs
// Module: Test Servers
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Small servers that behave as a test tells them to. So the clients for
// models and voices are tested over real connections, without a model and
// without the internet.
//
//   - FakeServer: answers HTTP requests with what the test gives it.
//   - FakeVoice: a stand-in for the voice in the cloud, over a WebSocket.
//   - open_a_shop: a place that offers a model to download.
//   - How it fits in: only built for tests, or with the "testing" feature,
//     which lets the tests of the other crates use it.
//   - Limits: they listen on this computer only, and run until the test
//     program ends.
// ============================================================================

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

// ============================================================================
// Public API: A Web Server
// ============================================================================

/// One request, as it arrived.
#[derive(Debug, Clone, Default)]
pub struct Received {
    /// Method and path, such as `POST /api/chat`.
    pub line: String,
    /// The header lines, like "Host: 127.0.0.1:1234".
    pub headers: Vec<String>,
    pub body: String,
}

impl Received {
    /// Returns the address that was asked, as "http://127.0.0.1:1234".
    pub fn site(&self) -> String {
        let host = self.headers.iter().find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.eq_ignore_ascii_case("host").then(|| value.trim())
        });
        format!("http://{}", host.unwrap_or_default())
    }
}

/// A web server with given answers, that remembers what it was asked.
pub struct FakeServer {
    address: String,
    received: Arc<Mutex<Vec<Received>>>,
}

impl FakeServer {
    /// Starts a server with one answer for each request, in order. The last one
    /// repeats. Each answer is a status, like 200, and a body.
    pub fn start(answers: Vec<(u16, &str)>) -> Self {
        let answers: Vec<(u16, String)> = answers
            .into_iter()
            .map(|(status, body)| (status, body.to_string()))
            .collect();
        Self::with(move |n, _| answers[n.min(answers.len() - 1)].clone())
    }

    /// Starts a server that works out each answer.
    ///
    /// `answer` gets how many requests came before, and the request. It returns a
    /// status and a body.
    pub fn with<B: AsRef<[u8]>>(
        answer: impl Fn(usize, &Received) -> (u16, B) + Send + Sync + 'static,
    ) -> Self {
        // Port 0 asks the system for any port that is free, so tests can run
        // side by side.
        let listener = TcpListener::bind("127.0.0.1:0").expect("no free port");
        let address = listener.local_addr().expect("no address").to_string();
        let received = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&received);
        std::thread::spawn(move || {
            for (n, stream) in listener.incoming().enumerate() {
                let Ok(mut stream) = stream else { continue };
                let Some(request) = read(&stream) else {
                    continue;
                };
                let (status, body) = answer(n, &request);
                // Written down before the answer goes out. So when a client has
                // its answer, the test finds the request in the list.
                log.lock().unwrap().push(request);
                let head = format!(
                    "HTTP/1.1 {status} x\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.as_ref().len()
                );
                let _ = stream.write_all(&[head.as_bytes(), body.as_ref()].concat());
            }
        });
        Self { address, received }
    }

    /// Returns the address of the server, without a slash at the end.
    pub fn url(&self) -> String {
        format!("http://{}", self.address)
    }

    /// Returns every request so far, the oldest first.
    pub fn requests(&self) -> Vec<Received> {
        self.received.lock().unwrap().clone()
    }
}

// ============================================================================
// Internal Helpers: Reading a Request
// ============================================================================

/// Returns the request on a connection, or None if it breaks off or is not
/// HTTP.
fn read(stream: &std::net::TcpStream) -> Option<Received> {
    let mut reader = BufReader::new(stream);
    let mut request = Received::default();
    let mut length = 0;
    let mut line = String::new();
    loop {
        line.clear();
        if reader.read_line(&mut line).ok()? == 0 {
            return None;
        }
        let text = line.trim_end();
        if text.is_empty() {
            break;
        }
        // The first line is "POST /api/chat HTTP/1.1". The version at its end
        // is cut off.
        if request.line.is_empty() {
            request.line = text.rsplit_once(' ')?.0.to_string();
            continue;
        }
        let lower = text.to_lowercase();
        if let Some(value) = lower.strip_prefix("content-length:") {
            length = value.trim().parse().ok()?;
        }
        request.headers.push(text.to_string());
    }
    // Exactly as many bytes as the header announced. Reading until the end
    // would wait forever, because the client keeps its side open for the
    // answer.
    let mut body = vec![0; length];
    reader.read_exact(&mut body).ok()?;
    request.body = String::from_utf8_lossy(&body).into_owned();
    Some(request)
}

// ============================================================================
// Public API: A Voice in the Cloud
// ============================================================================

/// How the pretend voice service behaves.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Behaves {
    /// Reads the text and sends sound, as it should.
    Well,
    /// Refuses the key when someone connects.
    WrongKey,
    /// Lets someone in and then says there is no money.
    NoBalance,
    /// Doesn't know the option that makes it start sooner.
    Old,
}

/// A stand-in for the voice in the cloud, over a real WebSocket.
pub struct FakeVoice {
    /// Where it listens, as "ws://127.0.0.1:1234/v1/realtime".
    pub endpoint: String,
    /// Everything that arrived, and the key it came with.
    pub got: Arc<Mutex<Vec<String>>>,
}

impl FakeVoice {
    /// Starts a pretend voice service that behaves like this.
    pub fn start(behaves: Behaves) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("no free port");
        let endpoint = format!("ws://{}/v1/realtime", listener.local_addr().unwrap());
        let got = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&got);
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let log = Arc::clone(&log);
                std::thread::spawn(move || serve_voice(stream, behaves, &log));
            }
        });
        Self { endpoint, got }
    }

    /// Returns everything that arrived so far, one message in a line.
    pub fn got(&self) -> String {
        self.got.lock().unwrap().join("\n")
    }
}

// ============================================================================
// Internal Helpers: The Voice Service
// ============================================================================

/// Speaks with one client until it hangs up, and writes everything that
/// arrives into `log`.
///
/// Clippy finds the error type of the closure below too big, but the library
/// decides that.
#[allow(clippy::result_large_err)]
fn serve_voice(stream: std::net::TcpStream, behaves: Behaves, log: &Mutex<Vec<String>>) {
    use tungstenite::handshake::server::{ErrorResponse, Request, Response};
    use tungstenite::Message;
    // Called while the connection is being made. It sees the key, and can
    // refuse.
    let greet = |request: &Request, response: Response| {
        let key = request.headers().get("Authorization");
        let key = key.and_then(|k| k.to_str().ok()).unwrap_or_default();
        log.lock().unwrap().push(format!("{} {key}", request.uri()));
        if behaves == Behaves::WrongKey {
            let body =
                r#"{"error":{"code":"invalid_api_key","message":"Incorrect API key provided"}}"#;
            let mut refusal = ErrorResponse::new(Some(body.to_string()));
            *refusal.status_mut() = tungstenite::http::StatusCode::UNAUTHORIZED;
            refusal
                .headers_mut()
                .insert("Content-Length", body.len().into());
            return Err(refusal);
        }
        Ok(response)
    };
    let Ok(mut line) = tungstenite::accept_hdr(stream, greet) else {
        return;
    };
    let mut ready = false;
    while let Ok(message) = line.read() {
        let Message::Text(text) = message else {
            continue;
        };
        log.lock().unwrap().push(text.to_string());
        // Sends one answer. It returns whether that worked, and nobody needs to
        // know.
        let mut say = |answer: &str| line.send(Message::text(answer)).is_ok();
        if text.contains("session.update") {
            if behaves == Behaves::Old && text.contains("reasoning") {
                say(
                    r#"{"type":"error","error":{"type":"invalid_request_error","code":"unknown_parameter","param":"session.reasoning","message":"Unknown parameter"}}"#,
                );
            } else {
                ready = true;
                say(r#"{"type":"session.updated"}"#);
            }
        } else if text.contains("response.create") && behaves == Behaves::NoBalance {
            say(
                r#"{"type":"response.done","response":{"status":"failed","status_details":{"error":{"code":"insufficient_quota","message":"You exceeded your current quota"}}}}"#,
            );
        } else if text.contains("response.create") && ready {
            // Two silent samples each.
            say(r#"{"type":"response.output_audio.delta","delta":"AAAAAA=="}"#);
            say(r#"{"type":"response.output_audio.delta","delta":"AAAAAA=="}"#);
            say(
                r#"{"type":"response.output_audio_transcript.done","transcript":"as it was said"}"#,
            );
            say(r#"{"type":"response.done","response":{"status":"completed"}}"#);
        }
    }
}

// ============================================================================
// Public API: A Place for Models
// ============================================================================

/// Starts a place for models that says how big they are, and has nothing to
/// give. Returns its address.
pub fn open_a_shop() -> String {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for mut caller in listener.incoming().flatten() {
            let mut asked = [0; 2048];
            let many = caller.read(&mut asked).unwrap_or(0);
            let asked = String::from_utf8_lossy(&asked[..many]).into_owned();
            let answer = if asked.contains("/manifests/") {
                let body = serde_json::json!({"layers": [{"size": 3_000_000}]}).to_string();
                format!(
                    "200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                )
            } else {
                // A client that asks for the first byte only learns from
                // "content-range" how big the whole file is.
                "206 Partial\r\ncontent-range: bytes 0-0/1000000\r\ncontent-length: 1\r\nconnection: close\r\n\r\nx"
                    .to_string()
            };
            let _ = caller.write_all(["HTTP/1.1 ", &answer].concat().as_bytes());
        }
    });
    address
}

// END OF FILE
