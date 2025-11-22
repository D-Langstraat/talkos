//
// ipc/mod.rs
// ----------------
// This file declares all submodules that make up the IPC (Inter-Process
// Communication) layer of TalkOS.
//
// The IPC subsystem is responsible for how different processes inside
// the OS talk to each other. In early versions of TalkOS, IPC will be
// simple and simulated. Later it will include:
//
//   • async message loops
//   • Unix domain sockets or TCP sockets
//   • communication between Core, Shell, and Skills Runtime
//   • routing structured messages (JSON, binary formats, etc.)
//
// This `mod.rs` file tells Rust which IPC-related code files belong
// to the `ipc` module.
//

// The message bus handles the actual communication layer. Later this
// will maintain live loops, listen for connections, and forward messages.
pub mod bus;

// This module contains message types and enums that define the format
// of communication between processes.
pub mod messages;
