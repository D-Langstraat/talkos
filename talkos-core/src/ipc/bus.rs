//
// ipc/bus.rs
// ----------------
// The IPC Bus is responsible for moving messages between different
// subsystems inside TalkOS. In early prototype versions, this module
// simulates message flow using simple function calls.
//
// In the future, the Bus will:
//
//   • listen for incoming connections (Shell, Skills, Local AI engine)
//   • run an async message loop using Tokio
//   • forward requests to the Inference Router
//   • return responses to calling processes
//   • support structured message formats (JSON, binary, etc.)
//
// Right now this is a STUB implementation. It shows how the pieces
// fit together without performing real network or IPC work.
//

use crate::core::inference_router::InferenceRouter;

pub struct IpcBus;

impl IpcBus {
    // Creates a new IPC Bus.
    // Later versions may track connections or maintain state.
    pub fn new() -> Self {
        IpcBus
    }

    // Starts the IPC bus. In a full implementation, this will:
    //   • run an async event loop
    //   • accept messages from Shell or other processes
    //   • handle multiple concurrent requests
    //   • route messages to the correct subsystem
    //
    // STUB BEHAVIOR:
    //   Simulates receiving a message and passes it to the router.
    pub fn start(&mut self, router: InferenceRouter) {
        println!("(stub) IPC bus starting…");

        // Simulated incoming message from TalkOS Shell.
        let incoming_message = "hello from shell (stub)";

        // Route the message through the inference engine.
        let response = router.route(incoming_message);

        // Output the stub response.
        println!("(stub) IPC bus received response: {}", response);

        // TODO (future):
        //   • convert this into an async loop
        //   • add socket listeners
        //   • handle multiple clients
        //   • integrate with message types (ipc/messages.rs)
    }
}
