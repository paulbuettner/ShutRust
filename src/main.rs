#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod settings;
mod timer;
mod tray;
mod win;

use std::{
    env, process,
    sync::{
        Arc, Mutex, MutexGuard, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant, SystemTime},
};

use eframe::egui;

use settings::Settings;
use timer::{Command, Engine, Event, WARN_BEFORE};
use win::{Instance, Window};

/// Something the user should know, shown in the window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice {
    /// The PC slept through the deadline, so nothing was done.
    Missed,
    /// The time was zero, too long, or there was no timer to postpone.
    Rejected,
    /// Windows refused, with its message.
    Failed(String),
}

/// State shared by the window, tray, pipe and worker threads.
#[derive(Clone)]
pub struct Shared {
    pub engine: Engine,
    /// The window still has to be hidden after its first frame. Cleared by any request to show it.
    pub start_hidden: Arc<AtomicBool>,
    settings: Arc<Mutex<Settings>>,
    notice: Arc<Mutex<Option<Notice>>>,
    window: Arc<OnceLock<(Window, egui::Context)>>,
}

impl Shared {
    fn new() -> Self {
        Self {
            engine: Engine::default(),
            start_hidden: Arc::default(),
            settings: Arc::new(Mutex::new(Settings::load())),
            notice: Arc::default(),
            window: Arc::default(),
        }
    }

    pub fn settings(&self) -> MutexGuard<'_, Settings> {
        self.settings.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn notice(&self) -> Option<Notice> {
        self.notice.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn set_notice(&self, notice: Option<Notice>) {
        *self.notice.lock().unwrap_or_else(|e| e.into_inner()) = notice;
    }

    /// Called once by the app when its window exists.
    pub fn set_window(&self, window: Window, ctx: egui::Context) {
        let _ = self.window.set((window, ctx));
    }

    /// Runs `f` on the window, if it exists yet, and redraws it.
    pub fn with_window(&self, f: impl FnOnce(Window)) {
        if let Some((window, ctx)) = self.window.get() {
            f(*window);
            ctx.request_repaint();
        }
    }

    /// Brings the window up with `how`, even if it is just being hidden at the start.
    fn bring_up(&self, how: impl FnOnce(Window)) {
        self.start_hidden.store(false, Ordering::SeqCst);
        self.with_window(how);
    }

    /// Shows a problem in the window and brings it up.
    fn report(&self, notice: Notice) {
        self.set_notice(Some(notice));
        self.bring_up(Window::show);
    }

    /// Carries out a command from the command line or the tray.
    pub fn run(&self, command: Command) {
        let ok = match command {
            Command::Start { when, action, force } => {
                let s = self.settings().clone();
                // The switch for a saved "force" is greyed out if the saved action cannot use it.
                let force = force.unwrap_or(s.force && s.action.can_force());
                let ok = self.engine.start(when, action.unwrap_or(s.action), force);
                // Too short for the later warning, so show it right away.
                if ok && self.in_last_minute() {
                    self.bring_up(Window::show_warning);
                }
                ok
            }
            Command::Add(extra) => self.engine.add(extra),
            Command::Cancel => {
                self.engine.cancel();
                true
            }
            Command::Show => {
                self.bring_up(Window::show);
                true
            }
            Command::Tray => true,
        };
        if ok {
            self.set_notice(None);
            self.with_window(|_| ());
        } else {
            self.report(Notice::Rejected);
        }
    }

    pub fn in_last_minute(&self) -> bool {
        self.engine.timer().is_some_and(|t| t.remaining(SystemTime::now()) <= WARN_BEFORE)
    }

    /// Watches the deadline. Independent of the window, which may be hidden.
    fn work(&self) {
        let mut last = (SystemTime::now(), Instant::now());
        loop {
            let now = (SystemTime::now(), Instant::now());
            // `Instant` also counts while the PC sleeps, so a difference means the clock was set.
            self.engine.follow_clock(last.0 + (now.1 - last.1), now.0);
            last = now;
            match self.engine.tick(SystemTime::now()) {
                Some(Event::Warn) => self.bring_up(Window::show_warning),
                Some(Event::Missed) => self.report(Notice::Missed),
                Some(Event::Fire(t)) => match win::execute(t.action, t.force) {
                    Ok(()) => self.with_window(|_| ()),
                    Err(e) => self.report(Notice::Failed(e)),
                },
                None => {}
            }
            thread::sleep(Duration::from_millis(200));
        }
    }
}

fn main() {
    let args: Vec<String> = env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    // Only for the uninstaller, so it is not in the help. Keeps the entry of a copy elsewhere.
    if args == ["--remove-autostart"] {
        if win::autostart_enabled() {
            let _ = win::set_autostart(false);
        }
        return;
    }
    let command = timer::parse_args(&args).unwrap_or_else(|e| fail(&format!("{e}\n\n{}", timer::USAGE)));

    let server = match win::claim_instance(&args) {
        Ok(Instance::First(server)) => server,
        Ok(Instance::Forwarded) => return,
        Err(e) => fail(&format!("Could not reach the running timer: {e}")),
    };
    match command {
        Command::Cancel => return,
        Command::Add(_) => {
            // Otherwise a later launch would hand its command to this dialog.
            drop(server);
            fail("There is no running timer to postpone.")
        }
        _ => {}
    }

    let shared = Shared::new();
    shared.run(command);
    let hidden = match command {
        Command::Tray => true,
        Command::Start { .. } => {
            shared.settings().hide_on_start && shared.notice().is_none() && !shared.in_last_minute()
        }
        _ => false,
    };
    shared.start_hidden.store(hidden, Ordering::SeqCst);

    let s = shared.clone();
    server.serve(move |args| {
        if let Ok(command) = timer::parse_args(&args) {
            s.run(command);
        }
    });
    let (s, lang) = (shared.clone(), shared.clone());
    tray::spawn(shared.engine.clone(), move || lang.settings().lang, move |c| s.run(c), || process::exit(0));
    let s = shared.clone();
    thread::spawn(move || s.work());

    if let Err(e) = app::run(shared) {
        fail(&format!("Could not open the window: {e}"));
    }
}

fn fail(text: &str) -> ! {
    win::error_box(text);
    process::exit(1)
}
