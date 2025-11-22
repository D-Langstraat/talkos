//
// ipc/messages.rs
// ----------------
// This module defines the message types used by the IPC (Inter-Process
// Communication) subsystem of TalkOS.
//
// Messages are the “language” spoken between processes such as:
//   • TalkOS Core
//   • TalkOS Shell
//   • Skills Runtime
//   • Local/Cloud inference engines
//
// Over time, this module will expand to include multiple message
// variants, structured command types, conversation IDs, and more.
//
// For now, this is a simple STUB so other modules can rely on
// shared message shapes without needing a complete IPC system yet.
//

// Basic message type for early IPC communication.
// Later versions may include:
//   • JSON or binary payloads
//   • enums with variants for different actions
//   • audio data, token streams, or structured commands
//   • system requests (open file, schedule task, etc.)
pub enum IpcMessage {
    // A simple text message sent between processes.
    // This will likely remain the core payload format early on.
    Text(String),
}
