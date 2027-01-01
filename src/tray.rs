//! Tray icon on its own thread, so it also works while the window is hidden.

use std::{
    ptr::null_mut,
    sync::Arc,
    thread,
    time::{Duration, SystemTime},
};

use tray_icon::{
    Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem},
};
use windows_sys::Win32::UI::{
    HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext},
    WindowsAndMessaging::{DispatchMessageW, GetMessageW, MSG, SetTimer, TranslateMessage, WM_TIMER},
};

use crate::{
    settings::Lang,
    timer::{self, Command, Engine, Timer},
};

const SNOOZE: Duration = Duration::from_secs(15 * 60);

/// Spawns the tray thread. `lang` is read on each refresh; `on_command` gets
/// Show, Cancel and Add; `on_quit` gets "Quit".
pub fn spawn(
    engine: Engine,
    lang: impl Fn() -> Lang + Send + 'static,
    on_command: impl Fn(Command) + Send + Sync + 'static,
    on_quit: impl Fn() + Send + 'static,
) {
    let on_command = Arc::new(on_command);
    let on_click = on_command.clone();
    // A handler, as clicks are sent and not posted: they would not wake the loop below.
    TrayIconEvent::set_event_handler(Some(move |event| {
        if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
            on_click(Command::Show);
        }
    }));

    thread::spawn(move || {
        // winit sets this for the process, but maybe only after the icon size is chosen.
        unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
        // Without a window, so the open menu swallows its ticks and never changes under the mouse.
        unsafe { SetTimer(null_mut(), 0, 1000, None) };
        let mut tray: Option<Tray> = None;
        let mut msg = MSG { message: WM_TIMER, ..Default::default() };
        loop {
            if msg.message == WM_TIMER && msg.hwnd.is_null() {
                // Explorer may not be ready at logon: try again on the next tick.
                // tray-icon itself brings the icon back when Explorer restarts.
                tray = tray.or_else(Tray::new);
                if tray.as_mut().is_some_and(|t| !t.refresh(lang(), engine.timer())) {
                    tray = None;
                }
            }
            if unsafe { GetMessageW(&mut msg, null_mut(), 0, 0) } <= 0 {
                return;
            }
            unsafe {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            while let Ok(event) = MenuEvent::receiver().try_recv() {
                match event.id.as_ref() {
                    "open" => on_command(Command::Show),
                    "add" => on_command(Command::Add(SNOOZE)),
                    "cancel" => on_command(Command::Cancel),
                    _ => {
                        // Removes the icon, which would stay as a ghost otherwise.
                        drop(tray);
                        on_quit();
                        return;
                    }
                }
            }
        }
    });
}

struct Tray {
    icon: TrayIcon,
    tooltip: String,
    menu_state: Option<(Lang, bool)>,
}

impl Tray {
    fn new() -> Option<Self> {
        let icon = TrayIconBuilder::new()
            .with_menu_on_left_click(false)
            // winresource embeds icon.ico as number 1.
            .with_icon(Icon::from_resource(1, None).ok()?)
            .build()
            .ok()?;
        Some(Self { icon, tooltip: String::new(), menu_state: None })
    }

    /// Updates what changed. False if the icon is not in the taskbar.
    fn refresh(&mut self, lang: Lang, timer: Option<Timer>) -> bool {
        let state = Some((lang, timer.is_some()));
        if self.menu_state != state {
            // A new menu, as muda's set_enabled blocks an item without greying it out.
            self.icon.set_menu(menu(lang, timer.is_some()).map(|m| Box::new(m) as _));
            self.menu_state = state;
        }
        let text = tooltip(lang, timer, SystemTime::now());
        if self.tooltip == text {
            return true;
        }
        let ok = self.icon.set_tooltip(Some(&text)).is_ok();
        self.tooltip = text;
        ok
    }
}

fn menu(lang: Lang, running: bool) -> Option<Menu> {
    let item = |id, de, en, enabled| MenuItem::with_id(id, lang.pick(de, en), enabled, None);
    let line = PredefinedMenuItem::separator;
    Menu::with_items(&[
        &item("open", "Öffnen", "Open", true),
        &line(),
        &item("add", "+15 Min", "+15 min", running),
        &item("cancel", "Abbrechen", "Cancel timer", running),
        &line(),
        &item("quit", "Beenden", "Quit", true),
    ])
    .ok()
}

fn tooltip(lang: Lang, timer: Option<Timer>, now: SystemTime) -> String {
    match timer {
        Some(t) => format!("{} in {}", lang.action(t.action), timer::format_remaining(t.remaining(now))),
        None => "P's Shutdown Timer".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::timer::{Action, When};

    #[test]
    fn tooltip_text() {
        let engine = Engine::default();
        assert_eq!(tooltip(Lang::De, None, SystemTime::now()), "P's Shutdown Timer");
        engine.start(When::In(Duration::from_secs(3909)), Action::Shutdown, false);
        let timer = engine.timer();
        let now = timer.unwrap().started;
        assert_eq!(tooltip(Lang::De, timer, now), "Herunterfahren in 1:05:09");
        assert_eq!(tooltip(Lang::En, timer, now), "Shut down in 1:05:09");
    }
}
