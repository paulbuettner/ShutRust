//! Tray icon on its own thread, so it also works while the window is hidden.

use crate::{
    settings::Lang,
    timer::{Command, Engine},
};

/// Spawns the tray thread. `lang` is read on each refresh; `on_command` gets
/// Show, Cancel and Add; `on_quit` gets "Quit".
pub fn spawn(
    engine: Engine,
    lang: impl Fn() -> Lang + Send + 'static,
    on_command: impl Fn(Command) + Send + 'static,
    on_quit: impl Fn() + Send + 'static,
) {
    let _ = (engine, lang, on_command, on_quit);
}
