// -------------------------------------------------------------
// interprocess_communication/codec.rs
// -------------------------------------------------------------
// TalkOS IPC Codec (v0.3 - Real JSON Serialization)
//
// This module provides encoding/decoding utilities for IPC
// messages moving between TalkOS components. In v0.3 we switch
// from stub behavior to real JSON serialization using `serde`.
//
// Why JSON?
//   • Human-readable for debugging
//   • Cross-language (Python skills runtime compatible)
//   • Works with sockets, pipes, stdin/stdout, etc.
//
// Later versions may support binary formats (e.g., MessagePack,
// CBOR, or custom framing), but JSON keeps v0.3 fast to build
// and easy to reason about.
// -------------------------------------------------------------

use crate::interprocess_communication::messages::IpcMessage;
use serde_json;

/// A typed result for codec operations.
pub type CodecResult<T> = Result<T, String>;

/// Encode an IpcMessage into UTF-8 JSON bytes.
///
/// Returns:
///   Ok(Vec<u8>)  → serialized message
///   Err(String)  → JSON serialization failed
///
/// Used by: IPC Bus, future shell/core transport layers.
pub fn encode(msg: &IpcMessage) -> CodecResult<Vec<u8>> {
    match serde_json::to_vec(msg) {
        Ok(bytes) => Ok(bytes),
        Err(err) => Err(format!("Codec encode failure: {}", err)),
    }
}

/// Decode UTF-8 JSON bytes into an IpcMessage.
///
/// Returns:
///   Ok(IpcMessage) → valid inbound IPC message
///   Err(String)    → parse error, malformed JSON, wrong structure
///
/// This will become essential once real IPC uses sockets/pipes.
pub fn decode(bytes: &[u8]) -> CodecResult<IpcMessage> {
    match serde_json::from_slice::<IpcMessage>(bytes) {
        Ok(msg) => Ok(msg),
        Err(err) => Err(format!("Codec decode failure: {}", err)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::interprocess_communication::messages::{
        IpcMessage, ShellToCoreMessage,
    };

    #[test]
    fn test_codec_roundtrip() {
        let msg = IpcMessage::ShellToCore(
            ShellToCoreMessage::UserText {
                request_id: "req-1".into(),
                conversation_id: "conv-1".into(),
                text: "hello world".into(),
                meta: serde_json::json!({ "x": 1 }),
            }
        );

        let encoded = encode(&msg).expect("encode failed");
        let decoded = decode(&encoded).expect("decode failed");

        // Roundtrip must reproduce original message.
        // This ensures stable IPC contract.
        match decoded {
            IpcMessage::ShellToCore(inner) => {
                match inner {
                    ShellToCoreMessage::UserText {
                        request_id,
                        conversation_id,
                        text,
                        meta,
                    } => {
                        assert_eq!(request_id, "req-1");
                        assert_eq!(conversation_id, "conv-1");
                        assert_eq!(text, "hello world");
                        assert_eq!(meta["x"], 1);
                    }
                    _ => panic!("unexpected variant"),
                }
            }
            _ => panic!("unexpected top-level variant"),
        }
    }
}
