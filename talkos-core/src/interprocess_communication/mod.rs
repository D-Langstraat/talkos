// ============================================================================
// File: talkos-core/src/interprocess_communication/mod.rs
// Module: Interprocess Communication
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// The messages between the older TalkOS shell and the core.
//
//   - messages: what can be said, as types.
//   - bus: takes a message and calls the part of the core that answers it.
//   - codec: turns a message into JSON and back.
//   - How it fits in: talkos-shell uses this. The service and the window have
//     messages of their own, in talkos-service/src/protocol.rs.
//   - Limits: shell and core run in one process today, so a message is handed
//     over in memory.
// ============================================================================

pub mod bus;
pub mod codec;
pub mod messages;

// END OF FILE
