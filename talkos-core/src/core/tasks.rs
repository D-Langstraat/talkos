// ============================================================================
// File: talkos-core/src/core/tasks.rs
// Module: Task Manager (stub)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// STUB: the place for work that goes on in the background of the older
// TalkOS shell. It has a type and a function to call, but starts nothing.
//
//   - Nothing in TalkOS uses it now.
//   - Planned, not built: background inference, regular maintenance, skills
//     that run on their own, sound processing and actions for later.
// ============================================================================

/// STUB: will hold the background tasks. It holds nothing yet.
pub struct TaskManager;

impl Default for TaskManager {
    /// Returns the same as `new`.
    fn default() -> Self {
        Self::new()
    }
}

impl TaskManager {
    /// Returns a task manager. There is nothing to set up yet.
    pub fn new() -> Self {
        TaskManager
    }

    /// STUB: prints the name of the task and starts no work.
    ///
    /// `name` is a name for people to read.
    pub fn spawn_task(&self, name: &str) {
        println!("(stub) spawning background task: {}", name);

        // TODO: start the work on Tokio, keep the state of each task so that it
        // can be canceled, and pass its result or error on.
    }
}

// END OF FILE
