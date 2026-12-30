// ============================================================================
// File: talkos-core/src/interprocess_communication/codec.rs
// Module: IPC Codec (JSON)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Turns the messages between the parts of TalkOS into bytes and back.
//
//   - Why JSON: a person can read it, every language has it, and it works
//     over sockets, pipes and files alike.
//   - How it fits in: the bus encodes each message to make sure that it could
//     be sent.
//   - Limits: the bytes are not sent anywhere yet, because both sides run in
//     one process.
// ============================================================================

use crate::interprocess_communication::messages::IpcMessage;
use serde_json;

/// The result of encoding or decoding. The error is text for the log.
pub type CodecResult<T> = Result<T, String>;

/// Returns the message as JSON bytes, or an error text if a value in it has no
/// form in JSON.
pub fn encode(msg: &IpcMessage) -> CodecResult<Vec<u8>> {
    match serde_json::to_vec(msg) {
        Ok(bytes) => Ok(bytes),
        Err(err) => Err(format!("Codec encode failure: {}", err)),
    }
}

/// Returns the message that is in these JSON bytes, or an error text if they
/// are not JSON or do not have the form of a message.
pub fn decode(bytes: &[u8]) -> CodecResult<IpcMessage> {
    match serde_json::from_slice::<IpcMessage>(bytes) {
        Ok(msg) => Ok(msg),
        Err(err) => Err(format!("Codec decode failure: {}", err)),
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::interprocess_communication::messages::{IpcMessage, ShellToCoreMessage};

    /// A message that goes to JSON and back still has its numbers and its text.
    #[test]
    fn test_codec_roundtrip() {
        let msg = IpcMessage::ShellToCore(ShellToCoreMessage::UserText {
            request_id: "req-1".into(),
            conversation_id: "conv-1".into(),
            text: "hello world".into(),
            meta: None,
            extra: serde_json::json!({}),
        });

        let encoded = encode(&msg).expect("encode failed");
        let decoded = decode(&encoded).expect("decode failed");

        // What comes back has to be what went in, or the two sides would
        // understand different things.
        match decoded {
            IpcMessage::ShellToCore(inner) => match inner {
                ShellToCoreMessage::UserText {
                    request_id,
                    conversation_id,
                    text,
                    ..
                } => {
                    assert_eq!(request_id, "req-1");
                    assert_eq!(conversation_id, "conv-1");
                    assert_eq!(text, "hello world");
                }
                _ => panic!("unexpected variant"),
            },
            _ => panic!("unexpected top-level variant"),
        }
    }
}

// END OF FILE
