//! Everything that talks to Windows directly.

use std::io;

use crate::timer::Action;

/// Carries out the action right now. Debug builds only print it.
pub fn execute(action: Action, force: bool) -> Result<(), String> {
    let _ = (action, force);
    todo!()
}

pub fn autostart_enabled() -> bool {
    false
}
pub fn set_autostart(on: bool) -> io::Result<()> {
    let _ = on;
    todo!()
}

pub fn system_is_german() -> bool {
    false
}

/// Blocking error dialog.
pub fn error_box(text: &str) {
    eprintln!("{text}")
}

/// The app window, usable from any thread, also while it is hidden.
#[derive(Clone, Copy)]
pub struct Window(pub isize);

impl Window {
    /// Shows, restores and focuses.
    pub fn show(self) {}
    /// Shows on top of everything without taking the keyboard focus.
    pub fn show_warning(self) {}
    pub fn hide(self) {}
}

pub enum Instance {
    /// This is the only instance; serve the pipe.
    First(PipeServer),
    /// Another instance took the arguments.
    Forwarded,
}

pub struct PipeServer;

/// Becomes the single instance of this user, or sends `args` to it.
pub fn claim_instance(args: &[String]) -> io::Result<Instance> {
    let _ = args;
    Ok(Instance::First(PipeServer))
}

impl PipeServer {
    /// Spawns a thread that calls `on_args` for each later launch.
    pub fn serve(self, on_args: impl Fn(Vec<String>) + Send + 'static) {
        let _ = on_args;
    }
}
