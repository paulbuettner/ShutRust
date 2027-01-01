//! The window.

use std::{
    env,
    f32::consts::TAU,
    fs,
    path::Path,
    sync::{Arc, atomic::Ordering::SeqCst},
    time::{Duration, SystemTime},
};

use chrono::{DateTime, Local, NaiveTime, Timelike};
use eframe::egui::{
    self, Align2, Color32, DragValue, FontData, FontDefinitions, FontFamily, FontId, Key, Pos2, Rect, RectAlign,
    Response, Sense, Shape, Stroke, StrokeKind, TextStyle, Tooltip, Ui, UiBuilder, Vec2, ViewportCommand, WidgetInfo,
    WindowLevel, accesskit::Role, lerp, pos2, vec2,
};

use crate::{
    Notice, Shared,
    settings::{Lang, Settings, Theme},
    timer::{Action, Command, MAX_DURATION, Timer, WARN_BEFORE, When, format_remaining},
    win::{self, Window},
};

const TITLE: &str = "ShutRust";
const SIZE: Vec2 = vec2(700.0, 460.0);
/// Width of the icon rail, height of the status bar.
const RAIL: f32 = 52.0;
const STATUS: f32 = 36.0;
const MARGIN: f32 = 16.0;
const GAP: f32 = 12.0;
/// Padding inside cards.
const PAD: f32 = 16.0;
const SMALL: f32 = 12.5;
const BODY: f32 = 14.0;
const DIGITS: &str = "digits";
/// Minutes that start a timer with one click.
const PRESETS: [u32; 11] = [1, 5, 10, 15, 30, 60, 90, 120, 180, 240, 300];

const ACCENT: Color32 = Color32::from_rgb(222, 120, 60);
const ON_ACCENT: Color32 = Color32::from_rgb(0x1C, 0x0E, 0x05);
const BLUE: Color32 = Color32::from_rgb(56, 139, 230);

/// All text colours reach 4.5:1 on every surface; `muted` also outlines controls.
struct Palette {
    bg: Color32,
    card: Color32,
    border: Color32,
    control: Color32,
    hover: Color32,
    /// Background of the active item.
    tint: Color32,
    text: Color32,
    muted: Color32,
    warn: Color32,
    good: Color32,
}

const DARK: Palette = Palette {
    bg: Color32::from_rgb(0x1F, 0x1F, 0x1F),
    card: Color32::from_rgb(0x2B, 0x2B, 0x2B),
    border: Color32::from_rgb(0x40, 0x40, 0x40),
    control: Color32::from_rgb(0x36, 0x36, 0x36),
    hover: Color32::from_rgb(0x42, 0x42, 0x42),
    tint: Color32::from_rgb(0x3D, 0x2C, 0x23),
    text: Color32::from_rgb(0xF0, 0xF0, 0xF0),
    muted: Color32::from_rgb(0xB0, 0xB0, 0xB0),
    warn: Color32::from_rgb(0xF0, 0x91, 0x50),
    good: Color32::from_rgb(0x6C, 0xC4, 0x80),
};

const LIGHT: Palette = Palette {
    bg: Color32::from_rgb(0xF3, 0xF3, 0xF3),
    card: Color32::from_rgb(0xFD, 0xFD, 0xFD),
    border: Color32::from_rgb(0xD9, 0xD9, 0xD9),
    control: Color32::from_rgb(0xF0, 0xF0, 0xF0),
    hover: Color32::from_rgb(0xE4, 0xE4, 0xE4),
    tint: Color32::from_rgb(0xFF, 0xEC, 0xDD),
    text: Color32::from_rgb(0x1C, 0x1C, 0x1C),
    muted: Color32::from_rgb(0x5A, 0x5D, 0x61),
    warn: Color32::from_rgb(0x9D, 0x43, 0x14),
    good: Color32::from_rgb(0x1E, 0x74, 0x38),
};

fn palette(ui: &Ui) -> &'static Palette {
    if ui.visuals().dark_mode { &DARK } else { &LIGHT }
}

struct App {
    shared: Shared,
    /// Set the timer by time of day instead of by duration.
    by_clock: bool,
    /// Chosen time of day in minutes.
    clock: u32,
    /// Open while `Some`; holds whether autostart is on, read once on opening.
    settings: Option<bool>,
    /// eframe always shows the window after its first frame. For a hidden start it is cloaked
    /// until it is hidden again.
    cloaked: bool,
    /// Mouse wheel steps not yet used.
    wheel: f32,
    height: f32,
}

pub fn run(shared: Shared) -> eframe::Result {
    let hidden = shared.start_hidden.load(SeqCst);
    let level = if shared.settings().always_on_top { WindowLevel::AlwaysOnTop } else { WindowLevel::Normal };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size(SIZE)
            .with_resizable(false)
            .with_maximize_button(false)
            .with_window_level(level)
            .with_active(!hidden)
            .with_icon(icon()),
        centered: true,
        ..Default::default()
    };
    eframe::run_native(
        TITLE,
        options,
        Box::new(move |cc| {
            // winit's window id is the HWND.
            let window = cc.winit_window().map(|w| Window(u64::from(w.id()) as isize)).ok_or("no window")?;
            if hidden {
                window.cloak(true);
            }
            set_style(&cc.egui_ctx);
            shared.set_window(window, cc.egui_ctx.clone());
            let clock = Local::now() + Duration::from_secs(60 * u64::from(shared.settings().minutes));
            Ok(Box::new(App {
                by_clock: false,
                clock: (clock.hour() * 60 + clock.minute()).next_multiple_of(5) % (24 * 60),
                settings: None,
                cloaked: hidden,
                wheel: 0.0,
                height: SIZE.y,
                shared,
            }))
        }),
    )
}

/// The first image in the .ico is a 256 px PNG.
fn icon() -> egui::IconData {
    let ico = include_bytes!("../icon.ico");
    let number = |at: usize| u32::from_le_bytes([ico[at], ico[at + 1], ico[at + 2], ico[at + 3]]) as usize;
    let (len, start) = (number(14), number(18));
    eframe::icon_data::from_png_bytes(&ico[start..start + len]).expect("icon.ico starts with a PNG")
}

fn font(family: &str, size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(family.into()))
}

fn light(size: f32) -> FontId {
    font("light", size)
}

fn semibold(size: f32) -> FontId {
    font("semibold", size)
}

fn regular(size: f32) -> FontId {
    FontId::proportional(size)
}

fn set_style(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    let dir = env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    for (family, file) in [
        (FontFamily::Proportional, "segoeui.ttf"),
        (light(0.0).family, "segoeuil.ttf"),
        (semibold(0.0).family, "seguisb.ttf"),
    ] {
        let mut names = fallback.clone();
        if let Ok(bytes) = fs::read(Path::new(&dir).join("Fonts").join(file)) {
            fonts.font_data.insert(file.into(), Arc::new(FontData::from_owned(bytes)));
            names.insert(0, file.into());
        }
        fonts.families.insert(family, names);
    }
    ctx.set_fonts(fonts);

    for (theme, p) in [(egui::Theme::Dark, &DARK), (egui::Theme::Light, &LIGHT)] {
        let mut style = (*ctx.style_of(theme)).clone();
        style.text_styles.insert(TextStyle::Name(DIGITS.into()), light(58.0));
        style.drag_value_text_style = TextStyle::Name(DIGITS.into());
        let v = &mut style.visuals;
        v.panel_fill = p.bg;
        v.override_text_color = Some(p.text);
        v.text_edit_bg_color = Some(Color32::TRANSPARENT);
        v.selection.bg_fill = ACCENT.gamma_multiply(0.35);
        v.selection.stroke = Stroke::new(0.0, p.text); // Colour of selected text.
        // Only the number fields use these; their box is painted by `field`.
        for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
            w.weak_bg_fill = Color32::TRANSPARENT;
            w.bg_stroke = Stroke::NONE;
            w.expansion = 0.0;
        }
        ctx.set_style_of(theme, style);
    }
}

impl eframe::App for App {
    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        visuals.panel_fill.to_normalized_gamma_f32()
    }

    // Not in `ui`, which is skipped while the window is minimized.
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        if self.cloaked && ctx.cumulative_pass_nr() > 0 {
            let hide = self.shared.start_hidden.load(SeqCst);
            match (hide, visible(frame)) {
                (true, true) => self.shared.with_window(Window::hide),
                // Asked for while it was being hidden.
                (false, false) => self.shared.with_window(Window::show),
                // Only now, as both are asynchronous.
                _ => {
                    self.shared.with_window(|w| w.cloak(false));
                    self.shared.start_hidden.store(false, SeqCst);
                    self.cloaked = false;
                }
            }
        }
        if ctx.input(|i| i.viewport().close_requested())
            && (self.shared.engine.timer().is_some() || win::autostart_enabled())
        {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.shared.with_window(Window::hide);
        }
        ctx.set_theme(match self.shared.settings().theme {
            Theme::System => egui::ThemePreference::System,
            Theme::Dark => egui::ThemePreference::Dark,
            Theme::Light => egui::ThemePreference::Light,
        });
    }

    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        let now = Local::now();
        let timer = self.shared.engine.timer();
        let window = ui.max_rect();
        let content = Rect::from_min_max(window.min + vec2(RAIL, 0.0), window.max - vec2(0.0, STATUS)).shrink(MARGIN);
        self.rail(ui, Rect::from_min_size(window.min, vec2(RAIL, window.height())), timer.is_some());
        // Always there, so that widget ids stay the same when a notice comes or goes.
        let banner = ui.scope(|ui| self.banner(ui, content)).inner;
        // The window grows by the banner, so nothing is covered.
        if self.height != SIZE.y + banner {
            self.height = SIZE.y + banner;
            ui.ctx().send_viewport_cmd(ViewportCommand::InnerSize(vec2(SIZE.x, self.height)));
        }
        let view = Rect::from_min_size(content.min + vec2(0.0, banner), content_size());
        // An id per view, or the focus would move on from Start to Cancel.
        let id = (self.settings.is_some(), timer.is_some());
        ui.scope_builder(UiBuilder::new().id_salt(id).max_rect(view), |ui| match (self.settings, timer) {
            (Some(autostart), _) => self.settings_view(ui, view, autostart),
            (None, Some(t)) => self.running_view(ui, view, &t, now),
            (None, None) => self.idle_view(ui, view, now),
        });
        self.status(ui, Rect::from_min_max(pos2(window.left() + RAIL, window.bottom() - STATUS), window.max), now);

        if self.cloaked {
            ui.ctx().request_repaint();
        } else if visible(frame) {
            let wait = match self.shared.engine.timer() {
                Some(t) => Duration::from_nanos(t.remaining(SystemTime::now()).subsec_nanos().into()),
                None => Duration::from_secs(60 - u64::from(now.second().min(59))),
            };
            ui.ctx().request_repaint_after(wait + Duration::from_millis(10));
        }
    }
}

fn content_size() -> Vec2 {
    SIZE - vec2(RAIL, STATUS) - Vec2::splat(2.0 * MARGIN)
}

/// Whether Windows shows the window; egui does not know about windows hidden by `ShowWindow`.
fn visible(frame: &eframe::Frame) -> bool {
    frame.winit_window().is_some_and(|w| w.is_visible() != Some(false))
}

impl App {
    fn lang(&self) -> Lang {
        self.shared.settings().lang
    }

    fn save(&self) {
        let settings = self.shared.settings().clone();
        if let Err(e) = settings.save() {
            self.shared.set_notice(Some(Notice::Failed(e.to_string())));
        }
    }

    fn start(&self, when: When) {
        let s = self.shared.settings().clone();
        let force = s.force && s.action.can_force();
        self.shared.run(Command::Start { when, action: Some(s.action), force: Some(force) });
        if self.shared.engine.timer().is_none() {
            return;
        }
        self.save();
        // In the last minute the window stays, as the only warning there is.
        let urgent = self.shared.in_last_minute();
        if s.hide_on_start && !s.always_on_top && !urgent && self.shared.notice().is_none() {
            self.shared.with_window(Window::hide);
        }
    }

    /// Returns the height it takes up.
    fn banner(&self, ui: &mut Ui, area: Rect) -> f32 {
        let Some(notice) = self.shared.notice() else { return 0.0 };
        let (p, lang) = (palette(ui), self.lang());
        let text = match notice {
            Notice::Missed => lang
                .pick(
                    "Der PC hat zur eingestellten Zeit geschlafen. Es wurde nichts ausgeführt.",
                    "The PC was asleep at the set time, so nothing was done.",
                )
                .into(),
            Notice::Rejected => lang
                .pick(
                    "Das geht nicht: Die Zeit ist null oder länger als 99:59 Stunden, oder es läuft kein Timer.",
                    "Not possible: the time is zero or longer than 99:59 hours, or no timer is running.",
                )
                .into(),
            Notice::Failed(e) => format!("{} {e}", lang.pick("Das hat nicht geklappt:", "That did not work:")),
        };
        let galley = ui.painter().layout(text.clone(), regular(SMALL), p.text, area.width() - 70.0);
        let height = (galley.size().y.max(16.0) + 20.0).ceil();
        let rect = Rect::from_min_size(area.min, vec2(area.width(), height));
        ui.allocate_rect(rect, Sense::hover()).widget_info(|| WidgetInfo::labeled(Role::Alert, true, &text));
        ui.painter().rect(rect, 8.0, p.card, Stroke::new(1.0, p.warn), StrokeKind::Inside);
        ui.painter().circle_filled(pos2(rect.left() + PAD, rect.center().y), 3.0, p.warn);
        ui.painter().galley(pos2(rect.left() + 28.0, rect.center().y - galley.size().y / 2.0), galley, p.text);
        let close = Rect::from_center_size(pos2(rect.right() - 20.0, rect.center().y), Vec2::splat(26.0));
        if icon_button(ui, close, lang.pick("Meldung schließen", "Dismiss message"), Sense::click(), cross_icon)
            .clicked()
        {
            self.shared.set_notice(None);
            ui.ctx().request_repaint();
        }
        height + GAP
    }

    /// The icon bar on the left that chooses the view.
    fn rail(&mut self, ui: &mut Ui, area: Rect, running: bool) {
        let (p, lang) = (palette(ui), self.lang());
        ui.painter().vline(area.right(), area.y_range(), Stroke::new(1.0, p.border));
        let item = |y: f32| Rect::from_center_size(pos2(area.center().x, y), vec2(40.0, 36.0));
        ui.painter().extend(logo(item(area.top() + 32.0).center(), p));
        ui.painter().hline(area.x_range(), area.top() + 62.0, Stroke::new(1.0, p.border));

        let (first, second) = (item(area.top() + 88.0), item(area.top() + 128.0));
        let main = self.settings.is_none();
        if running {
            let name = lang.pick("Laufender Timer", "Running timer");
            if nav_item(ui, first, name, main, pulse_icon) {
                self.settings = None;
            }
        } else {
            if nav_item(ui, first, lang.pick("Dauer", "Duration"), main && !self.by_clock, hourglass_icon) {
                (self.settings, self.by_clock) = (None, false);
            }
            if nav_item(ui, second, lang.pick("Uhrzeit", "Time of day"), main && self.by_clock, clock_icon) {
                (self.settings, self.by_clock) = (None, true);
            }
        }
        ui.painter().hline(area.x_range(), area.bottom() - 52.0, Stroke::new(1.0, p.border));
        let name = lang.pick("Einstellungen", "Settings");
        if nav_item(ui, item(area.bottom() - 26.0), name, !main, gear_icon) && main {
            self.settings = Some(win::autostart_enabled());
        }
    }

    fn status(&self, ui: &mut Ui, area: Rect, now: DateTime<Local>) {
        let (p, lang) = (palette(ui), self.lang());
        ui.painter().hline(area.x_range(), area.top(), Stroke::new(1.0, p.border));
        let (color, state, fact) = match self.shared.engine.timer() {
            Some(t) => {
                let fact = format!("{}  ·  {}", lang.action(t.action), until_text(lang, t.deadline.into(), now));
                if t.remaining(now.into()) <= WARN_BEFORE {
                    (p.warn, lang.pick("Letzte Minute", "Last minute"), fact)
                } else {
                    (p.good, lang.pick("Läuft", "Running"), fact)
                }
            }
            None => {
                let action = lang.action(self.shared.settings().action);
                (p.muted, lang.pick("Bereit", "Ready"), format!("{} {action}", lang.pick("Aktion:", "Action:")))
            }
        };
        say(ui, area, Role::Status, &format!("{state}. {fact}"));
        let y = area.center().y;
        let put = |x: f32, text: &str, color| {
            ui.painter().text(pos2(x, y), Align2::LEFT_CENTER, text, regular(SMALL), color).right()
        };
        let x = put(area.left() + MARGIN, "Shut", p.text);
        let x = put(x, "Rust", p.warn) + 5.0;
        let x = put(x, env!("CARGO_PKG_VERSION"), p.muted) + 12.0;
        ui.painter().vline(x, area.y_range(), Stroke::new(1.0, p.border));
        ui.painter().circle_filled(pos2(x + 15.0, y), 3.0, color);
        let x = put(x + 23.0, state, color);
        put(x + 16.0, &fact, p.text);
    }

    fn idle_view(&mut self, ui: &mut Ui, area: Rect, now: DateTime<Local>) {
        let (p, lang) = (palette(ui), self.lang());
        let focused = ui.memory(|m| m.focused());

        let top = heading(ui, area, lang.pick("Sofort starten", "Start right away"));
        let gap = 6.0;
        let width = (area.width() + gap) / PRESETS.len() as f32;
        for (i, minutes) in PRESETS.into_iter().enumerate() {
            let rect = Rect::from_min_size(pos2(area.left() + i as f32 * width, top), vec2(width - gap, 30.0));
            let (text, name) = preset_text(lang, minutes);
            if clicked_once(&button(ui, rect, &text, &name, false)) {
                self.shared.settings().minutes = minutes;
                self.start(When::In(Duration::from_secs(60 * u64::from(minutes))));
            }
        }

        let cards = Rect::from_min_max(pos2(area.left(), top + 30.0 + GAP), area.max);
        let (left, right) = cards.split_left_right_at_x(cards.center().x);
        let left = card(ui, left.with_max_x(left.right() - GAP / 2.0));
        let right = card(ui, right.with_min_x(right.left() + GAP / 2.0));

        let top = heading(
            ui,
            left,
            if self.by_clock { lang.pick("Uhrzeit", "Time of day") } else { lang.pick("Dauer", "Duration") },
        );
        let typing = self.time_fields(ui, pos2(left.left(), top + 88.0), lang);
        let when = if self.by_clock {
            When::At(NaiveTime::from_num_seconds_from_midnight_opt(self.clock * 60, 0).unwrap_or_default())
        } else {
            When::In(Duration::from_secs(60 * u64::from(self.shared.settings().minutes)))
        };
        let deadline = when.deadline(now);
        let caption = match deadline {
            Some(at) if self.by_clock => {
                format!("in {}", span_text(at.duration_since(now.into()).unwrap_or_default()))
            }
            Some(at) => until_text(lang, at.into(), now),
            None => lang.pick("Zeit einstellen", "Set a time").into(),
        };
        let line = Rect::from_min_size(pos2(left.left(), top + 170.0), vec2(left.width(), 20.0));
        say(ui, line, Role::Label, &caption);
        ui.painter().text(line.left_center(), Align2::LEFT_CENTER, &caption, regular(BODY), p.muted);

        // Enter starts unless it belongs to another focused control; held keys do not count.
        let enter = ui.input(|i| {
            i.events.iter().any(|e| matches!(e, egui::Event::Key { key: Key::Enter, pressed: true, repeat: false, .. }))
        }) && (focused.is_none() || typing);
        ui.add_enabled_ui(deadline.is_some(), |ui| {
            let text = lang.pick("Starten", "Start");
            let r = button(ui, left.with_min_y(left.bottom() - 40.0), text, text, true);
            if clicked_once(&r) || (enter && deadline.is_some()) {
                self.start(when);
            }
        });

        let (mut action, mut force) = {
            let s = self.shared.settings();
            (s.action, s.force)
        };
        let mut y = heading(ui, right, lang.pick("Aktion", "Action"));
        for a in Action::ALL {
            let rect = Rect::from_min_size(pos2(right.left(), y), vec2(right.width(), 34.0));
            if list_item(ui, rect, lang.action(a), action == a) {
                action = a;
            }
            y += 36.0;
        }
        let rect = right.with_min_y(right.bottom() - 40.0);
        ui.painter().hline(right.expand(PAD).x_range(), rect.top() - 10.0, Stroke::new(1.0, p.border));
        ui.add_enabled_ui(action.can_force(), |ui| {
            let mut on = force && action.can_force();
            let (title, hint) = (
                lang.pick("Apps zwangsweise schließen", "Force apps to close"),
                lang.pick("Ungespeichertes geht verloren.", "Unsaved work is lost."),
            );
            if switch(ui, rect, title, hint, &mut on) {
                force = on;
            }
        });
        let changed = {
            let mut s = self.shared.settings();
            let old = (s.action, s.force);
            (s.action, s.force) = (action, force);
            old != (action, force)
        };
        if changed {
            self.save();
            ui.ctx().request_repaint();
        }
    }

    /// Hour and minute. `origin` is the middle of their left edge. True while one has the keyboard.
    fn time_fields(&mut self, ui: &mut Ui, origin: Pos2, lang: Lang) -> bool {
        let p = palette(ui);
        let old = if self.by_clock { self.clock } else { self.shared.settings().minutes };
        let max = if self.by_clock { 24 * 60 - 1 } else { (MAX_DURATION.as_secs() / 60) as u32 };
        let (mut h, mut m) = (old.min(max) / 60, old.min(max) % 60);

        // Typing 90 minutes gives 1 h 30 min. Not while dragging, which would carry again in every frame.
        let carry = !self.by_clock && !ui.input(|i| i.pointer.any_down());
        let mut step = 0;
        let mut typing = false;
        let (colon, hours, minutes) = if self.by_clock { (":", 2, "") } else { ("h", 1, "min") };
        let fields = [
            (&mut h, max / 60, 60, hours, colon, lang.pick("Stunden", "Hours")),
            (&mut m, if carry { 99 } else { 59 }, 5, 2, minutes, lang.pick("Minuten", "Minutes")),
        ];
        let mut x = origin.x;
        for (value, field_max, size, digits, unit, name) in fields {
            let rect = Rect::from_min_size(pos2(x, origin.y - 38.0), vec2(92.0, 76.0));
            ui.painter().rect_filled(rect, 6.0, p.control);
            let r = ui.place(
                rect,
                DragValue::new(value)
                    .range(0..=field_max)
                    .speed(0.1)
                    .custom_formatter(move |v, _| format!("{v:0digits$}"))
                    .clip_text(true)
                    .min_size(rect.size()),
            );
            typing |= r.has_focus() || r.lost_focus();
            let stroke = if r.has_focus() {
                Stroke::new(2.0, ACCENT)
            } else {
                Stroke::new(1.0, if r.hovered() { p.muted } else { p.border })
            };
            ui.painter().rect_stroke(rect, 6.0, stroke, StrokeKind::Inside);
            r.accessible_name(name);
            let at = rect.right_bottom() + vec2(8.0, -14.0);
            x = ui.painter().text(at, Align2::LEFT_BOTTOM, unit, regular(20.0), p.muted).right() + 10.0;

            for (direction, what) in [(1, lang.pick("mehr", "more")), (-1, lang.pick("weniger", "less"))] {
                let y = rect.center().y - direction as f32 * (rect.height() / 2.0 + 14.0);
                let at = Rect::from_center_size(pos2(rect.center().x, y), vec2(60.0, 22.0));
                // Not a tab stop: the arrow keys do the same in the field.
                let r = icon_button(ui, at, &format!("{name}: {what}"), Sense::CLICK, |c, s| {
                    let d = direction as f32 * 2.5;
                    vec![Shape::line(vec![c + vec2(-5.0, d), c - vec2(0.0, d), c + vec2(5.0, d)], s)]
                });
                if r.clicked() {
                    step = direction * size;
                }
            }
            if ui.rect_contains_pointer(rect.expand2(vec2(0.0, 26.0))) {
                self.wheel += ui.input(|i| {
                    i.events
                        .iter()
                        .map(|e| match e {
                            egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta, .. } => delta.y / 40.0,
                            egui::Event::MouseWheel { delta, .. } => delta.y,
                            _ => 0.0,
                        })
                        .sum::<f32>()
                });
                step += self.wheel.trunc() as i32 * size;
                self.wheel = self.wheel.fract();
            }
        }

        let new = stepped(h * 60 + m, step, max, self.by_clock);
        if new != old {
            if self.by_clock {
                self.clock = new;
            } else {
                self.shared.settings().minutes = new;
            }
            ui.ctx().request_repaint();
        }
        typing
    }

    fn running_view(&mut self, ui: &mut Ui, area: Rect, t: &Timer, now: DateTime<Local>) {
        let (p, lang) = (palette(ui), self.lang());
        let (left, end) = (t.remaining(now.into()), DateTime::<Local>::from(t.deadline));
        let urgent = left <= WARN_BEFORE;
        let color = if urgent { ACCENT } else { BLUE };

        let strip = area.with_max_y(area.top() + 104.0);
        card(ui, strip);
        let total = span_text(t.deadline.duration_since(t.started).unwrap_or_default());
        let closing = if t.force && t.action.can_force() {
            lang.pick("Apps werden zwangsweise geschlossen", "Apps will be forced to close")
        } else {
            ""
        };
        let text = if urgent { p.warn } else { p.text };
        let stats = [
            (
                0.0,
                color,
                lang.pick("Verbleibend", "Remaining"),
                format_remaining(left),
                42.0,
                text,
                format!("{} {total}", lang.pick("von", "of")),
            ),
            (
                204.0,
                ACCENT,
                lang.pick("Endet um", "Ends at"),
                end.format("%H:%M").to_string(),
                42.0,
                p.text,
                day_text(lang, end, now),
            ),
            (360.0, p.good, lang.pick("Aktion", "Action"), lang.action(t.action).into(), 26.0, p.text, closing.into()),
        ];
        for (x, dot, label, value, size, color, sub) in stats {
            let at = strip.min + vec2(x + PAD, 0.0);
            say(
                ui,
                Rect::from_min_size(at, vec2(100.0, strip.height())),
                Role::Label,
                &format!("{label}: {value} {sub}"),
            );
            let paint = ui.painter();
            paint.circle_filled(at + vec2(3.0, 20.0), 3.0, dot);
            paint.text(at + vec2(13.0, 20.0), Align2::LEFT_CENTER, label, regular(SMALL), p.text);
            paint.text(at + vec2(0.0, 52.0), Align2::LEFT_CENTER, value, light(size), color);
            paint.text(at + vec2(0.0, 86.0), Align2::LEFT_CENTER, sub, regular(SMALL), p.muted);
            if x > 0.0 {
                paint.vline(at.x - PAD, strip.y_range(), Stroke::new(1.0, p.border));
            }
        }

        let buttons = area.with_min_y(area.bottom() - 36.0);
        let inner = card(
            ui,
            Rect::from_min_max(pos2(area.left(), strip.bottom() + GAP), pos2(area.right(), buttons.top() - GAP)),
        );
        chart(ui, inner, t, now, color, lang.pick("Restzeit", "Time left"));

        let mut x = area.left();
        for minutes in [5, 15, 30] {
            let name =
                format!("{} {minutes} {}", lang.pick("Verschieben um", "Postpone by"), lang.pick("Minuten", "minutes"));
            let rect = Rect::from_min_size(pos2(x, buttons.top()), vec2(92.0, buttons.height()));
            if button(ui, rect, &format!("+{minutes} min"), &name, false).clicked() {
                self.shared.run(Command::Add(Duration::from_secs(60 * minutes)));
            }
            x += 92.0 + 6.0;
        }
        let text = lang.pick("Timer abbrechen", "Cancel timer");
        if clicked_once(&button(ui, buttons.with_min_x(area.right() - 180.0), text, text, false)) {
            self.shared.run(Command::Cancel);
        }
    }

    fn settings_view(&mut self, ui: &mut Ui, area: Rect, mut autostart: bool) {
        let (p, old) = (palette(ui), self.shared.settings().clone());
        let (lang, mut s) = (old.lang, old.clone());
        if ui.input(|i| i.key_pressed(Key::Escape)) {
            self.settings = None;
            ui.ctx().request_repaint();
        }
        let title = lang.pick("Einstellungen", "Settings");
        say(ui, area.with_max_y(area.top() + 30.0), Role::Heading, title);
        ui.painter().text(area.left_top() + vec2(0.0, 12.0), Align2::LEFT_CENTER, title, semibold(18.0), p.text);

        let inner = card(ui, Rect::from_min_size(area.min + vec2(0.0, 38.0), vec2(area.width(), 322.0)));
        let row = |i: usize| {
            let rect = Rect::from_min_size(inner.min + vec2(0.0, i as f32 * 62.0), vec2(inner.width(), 42.0));
            if i > 0 {
                ui.painter().hline(inner.expand(PAD).x_range(), rect.top() - 10.0, Stroke::new(1.0, p.border));
            }
            rect
        };
        let rows: [Rect; 5] = std::array::from_fn(row);

        let name = lang.pick("Sprache", "Language");
        tabs(ui, rows[0], name, &[(Lang::De, "Deutsch"), (Lang::En, "English")], &mut s.lang);
        let themes = [
            (Theme::System, lang.pick("Wie Windows", "Like Windows")),
            (Theme::Dark, lang.pick("Dunkel", "Dark")),
            (Theme::Light, lang.pick("Hell", "Light")),
        ];
        tabs(ui, rows[1], lang.pick("Darstellung", "Appearance"), &themes, &mut s.theme);
        switch(
            ui,
            rows[2],
            lang.pick("Immer im Vordergrund", "Always on top"),
            lang.pick("Bleibt vor allen anderen Fenstern.", "Stays in front of all other windows."),
            &mut s.always_on_top,
        );
        ui.add_enabled_ui(!s.always_on_top, |ui| {
            switch(
                ui,
                rows[3],
                lang.pick("Nach dem Starten ausblenden", "Hide after starting"),
                lang.pick("Der Timer läuft im Infobereich weiter.", "The timer keeps running in the tray."),
                &mut s.hide_on_start,
            );
        });
        if switch(
            ui,
            rows[4],
            lang.pick("Mit Windows starten", "Start with Windows"),
            lang.pick("Startet unsichtbar im Infobereich.", "Starts hidden in the tray."),
            &mut autostart,
        ) {
            match win::set_autostart(autostart) {
                Ok(()) => self.settings = Some(autostart),
                Err(e) => self.shared.set_notice(Some(Notice::Failed(e.to_string()))),
            }
            ui.ctx().request_repaint();
        }

        if s != old {
            if s.always_on_top != old.always_on_top {
                let level = if s.always_on_top { WindowLevel::AlwaysOnTop } else { WindowLevel::Normal };
                ui.ctx().send_viewport_cmd(ViewportCommand::WindowLevel(level));
            }
            self.change(s);
            ui.ctx().request_repaint();
        }
    }

    fn change(&self, s: Settings) {
        *self.shared.settings() = s;
        self.save();
    }
}

/// Moves `total` minutes by `step`, snapping minute steps to multiples of five.
fn stepped(total: u32, step: i32, max: u32, wrap: bool) -> u32 {
    let (mut total, max) = (total as i32, max as i32);
    if step % 60 != 0 && total % 5 != 0 {
        total += if step > 0 { -(total % 5) } else { 5 - total % 5 };
    }
    let new = total + step;
    if wrap { new.rem_euclid(max + 1) as u32 } else { new.clamp(0, max) as u32 }
}

fn until_text(lang: Lang, at: DateTime<Local>, now: DateTime<Local>) -> String {
    let (until, time) = (lang.pick("bis", "until"), at.format("%H:%M"));
    if at.date_naive() == now.date_naive() {
        format!("{until} {time}")
    } else {
        format!("{until} {} {time}", day_text(lang, at, now))
    }
}

fn day_text(lang: Lang, at: DateTime<Local>, now: DateTime<Local>) -> String {
    match (at.date_naive() - now.date_naive()).num_days() {
        0 => lang.pick("heute", "today").into(),
        1 => lang.pick("morgen", "tomorrow").into(),
        _ => at.format(lang.pick("%d.%m.", "%d %b")).to_string(),
    }
}

fn span_text(d: Duration) -> String {
    let minutes = d.as_secs().div_ceil(60);
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

/// Short text for the button and a spoken one.
fn preset_text(lang: Lang, minutes: u32) -> (String, String) {
    let text = match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h}:{m:02} h"),
    };
    let name = format!("{text}, {}", lang.pick("sofort starten", "start right away"));
    (text, name)
}

/// A node for screen readers, for text that is only painted.
fn say(ui: &mut Ui, rect: Rect, role: Role, text: &str) {
    ui.allocate_rect(rect, Sense::hover()).widget_info(|| WidgetInfo::labeled(role, true, text));
}

/// A small title at the top of `area`. Returns where the content below it begins.
fn heading(ui: &mut Ui, area: Rect, text: &str) -> f32 {
    say(ui, area.with_max_y(area.top() + 18.0), Role::Label, text);
    ui.painter().text(area.min + vec2(0.0, 7.0), Align2::LEFT_CENTER, text, regular(SMALL), palette(ui).muted);
    area.top() + 24.0
}

/// Paints a card and returns the area inside its padding.
fn card(ui: &Ui, rect: Rect) -> Rect {
    let p = palette(ui);
    ui.painter().rect(rect, 8.0, p.card, Stroke::new(1.0, p.border), StrokeKind::Inside);
    rect.shrink(PAD)
}

fn focus_ring(ui: &Ui, r: &Response) {
    if r.has_focus() {
        ui.painter().rect_stroke(r.rect, 6.0, Stroke::new(2.0, palette(ui).text), StrokeKind::Outside);
    }
}

/// Ignores the second half of a double click, which would hit the button that took this one's
/// place, such as Cancel after Start.
fn clicked_once(r: &Response) -> bool {
    r.clicked() && !r.double_clicked() && !r.triple_clicked()
}

fn button(ui: &mut Ui, rect: Rect, text: &str, name: &str, primary: bool) -> Response {
    let p = palette(ui);
    let r = ui.allocate_rect(rect, Sense::click());
    r.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), name));
    let (fill, color, font) = match (primary && ui.is_enabled(), r.hovered()) {
        (true, false) => (ACCENT, ON_ACCENT, semibold(15.0)),
        (true, true) => (ACCENT.lerp_to_gamma(Color32::WHITE, 0.15), ON_ACCENT, semibold(15.0)),
        (false, hovered) => (if hovered { p.hover } else { p.control }, p.text, regular(13.5)),
    };
    let fill = if r.is_pointer_button_down_on() { fill.lerp_to_gamma(p.bg, 0.3) } else { fill };
    let stroke = if primary { Stroke::NONE } else { Stroke::new(1.0, p.border) };
    ui.painter().rect(rect, 6.0, fill, stroke, StrokeKind::Inside);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, font, color);
    focus_ring(ui, &r);
    r
}

fn icon_button(
    ui: &mut Ui,
    rect: Rect,
    name: &str,
    sense: Sense,
    icon: impl FnOnce(Pos2, Stroke) -> Vec<Shape>,
) -> Response {
    let p = palette(ui);
    let r = ui.allocate_rect(rect, sense);
    r.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), name));
    if r.hovered() {
        ui.painter().rect_filled(rect, 6.0, p.hover);
    }
    ui.painter().extend(icon(rect.center(), Stroke::new(1.5, if r.hovered() { p.text } else { p.muted })));
    focus_ring(ui, &r);
    r
}

/// Background and orange bar of the chosen entry in the rail or a list. Reacts to clicks.
fn entry(ui: &mut Ui, rect: Rect, role: Role, name: &str, on: bool) -> Response {
    let p = palette(ui);
    let r = ui.allocate_rect(rect, Sense::click());
    r.widget_info(|| WidgetInfo::selected(role, ui.is_enabled(), on, name));
    if on || r.hovered() {
        ui.painter().rect_filled(rect, 6.0, if on { p.tint } else { p.hover });
    }
    if on {
        let bar = Rect::from_center_size(rect.left_center() + vec2(1.5, 0.0), vec2(3.0, rect.height() * 0.55));
        ui.painter().rect_filled(bar, 1.5, ACCENT);
    }
    focus_ring(ui, &r);
    r
}

fn nav_item(ui: &mut Ui, rect: Rect, name: &str, on: bool, icon: impl FnOnce(Pos2, Stroke) -> Vec<Shape>) -> bool {
    let r = entry(ui, rect, Role::Tab, name, on);
    ui.painter().extend(icon(rect.center(), Stroke::new(1.5, if on { palette(ui).warn } else { palette(ui).text })));
    // Beside the item, where it does not cover the next one.
    let mut tooltip = Tooltip::for_enabled(&r);
    tooltip.popup = tooltip.popup.align(RectAlign::RIGHT);
    tooltip.show(|ui| ui.label(name));
    if r.clicked() {
        ui.ctx().request_repaint();
    }
    r.clicked()
}

fn list_item(ui: &mut Ui, rect: Rect, text: &str, on: bool) -> bool {
    let r = entry(ui, rect, Role::RadioButton, text, on);
    let at = rect.left_center() + vec2(14.0, 0.0);
    ui.painter().text(at, Align2::LEFT_CENTER, text, regular(BODY), palette(ui).text);
    r.clicked()
}

/// A labelled row of options of which one is chosen.
fn tabs<T: Copy + PartialEq>(ui: &mut Ui, row: Rect, group: &str, options: &[(T, &str)], value: &mut T) {
    let p = palette(ui);
    ui.painter().text(row.left_center(), Align2::LEFT_CENTER, group, regular(BODY), p.text);
    let size = vec2(112.0, 32.0);
    for (i, &(option, text)) in options.iter().enumerate() {
        let x = row.right() - (options.len() - i) as f32 * size.x;
        let rect = Rect::from_min_size(pos2(x, row.center().y - size.y / 2.0), size);
        let r = ui.allocate_rect(rect, Sense::click());
        if r.clicked() {
            *value = option;
        }
        let on = *value == option;
        r.widget_info(|| WidgetInfo::selected(Role::RadioButton, ui.is_enabled(), on, format!("{group}: {text}")));
        if on || r.hovered() {
            ui.painter().rect_filled(rect, 6.0, if on { p.hover } else { p.control });
        }
        if on {
            let line = Rect::from_center_size(rect.center_bottom() - vec2(0.0, 2.5), vec2(24.0, 3.0));
            ui.painter().rect_filled(line, 1.5, ACCENT);
        }
        ui.painter().text(rect.center() - vec2(0.0, 1.0), Align2::CENTER_CENTER, text, regular(BODY), p.text);
        focus_ring(ui, &r);
    }
}

/// A labelled on/off switch over the full width. True if it was changed.
fn switch(ui: &mut Ui, rect: Rect, title: &str, hint: &str, on: &mut bool) -> bool {
    let p = palette(ui);
    let r = ui.allocate_rect(rect.expand2(vec2(8.0, 2.0)), Sense::click());
    if r.clicked() {
        *on = !*on;
    }
    r.widget_info(|| WidgetInfo::selected(Role::Switch, ui.is_enabled(), *on, format!("{title}. {hint}")));
    if r.hovered() {
        ui.painter().rect_filled(r.rect, 6.0, p.control);
    }
    let (left, y) = (rect.left(), rect.center().y);
    ui.painter().text(pos2(left, y - 9.0), Align2::LEFT_CENTER, title, regular(BODY), p.text);
    ui.painter().text(pos2(left, y + 9.0), Align2::LEFT_CENTER, hint, regular(SMALL), p.muted);
    let track = Rect::from_center_size(pos2(rect.right() - 20.0, y), vec2(40.0, 20.0));
    if *on {
        ui.painter().rect_filled(track, 10.0, ACCENT);
        ui.painter().circle_filled(track.center() + vec2(10.0, 0.0), 6.5, ON_ACCENT);
    } else {
        ui.painter().rect(track, 10.0, p.card, Stroke::new(1.2, p.muted), StrokeKind::Inside);
        ui.painter().circle_filled(track.center() - vec2(10.0, 0.0), 5.5, p.muted);
    }
    focus_ring(ui, &r);
    r.clicked()
}

/// Remaining time from the start at the top left to the deadline at the bottom right.
fn chart(ui: &mut Ui, area: Rect, t: &Timer, now: DateTime<Local>, color: Color32, title: &str) {
    let p = palette(ui);
    let left = t.fraction_left(now.into());
    let percent = format!("{:.0} %", left * 100.0);
    say(ui, area, Role::Label, &format!("{title}: {percent}"));
    let paint = ui.painter();
    let end = paint.text(area.min + vec2(0.0, 7.0), Align2::LEFT_CENTER, title, regular(BODY), p.text).right();
    let strong = if color == BLUE { p.good } else { p.warn };
    paint.text(pos2(end + 12.0, area.top() + 7.0), Align2::LEFT_CENTER, percent, regular(BODY), strong);

    let plot = Rect::from_min_max(area.min + vec2(0.0, 24.0), area.max - vec2(0.0, 20.0));
    let grid = Stroke::new(1.0, p.border.gamma_multiply(0.6));
    for i in 1..8 {
        paint.vline(lerp(plot.x_range(), i as f32 / 8.0), plot.y_range(), grid);
    }
    for i in 1..4 {
        paint.hline(plot.x_range(), lerp(plot.y_range(), i as f32 / 4.0), grid);
    }
    let point = pos2(lerp(plot.right()..=plot.left(), left), lerp(plot.bottom()..=plot.top(), left));
    let rest = vec![point, plot.right_bottom(), pos2(point.x, plot.bottom())];
    paint.add(Shape::convex_polygon(rest, color.gamma_multiply(0.18), Stroke::NONE));
    paint.line_segment([plot.left_top(), point], Stroke::new(1.5, p.muted.gamma_multiply(0.6)));
    paint.line_segment([point, plot.right_bottom()], Stroke::new(2.0, color));
    paint.rect_stroke(plot, 3.0, Stroke::new(1.0, color.gamma_multiply(0.7)), StrokeKind::Inside);
    paint.vline(point.x, plot.y_range(), Stroke::new(1.5, ACCENT));
    paint.circle_filled(point, 3.5, ACCENT);

    for (at, align, time) in
        [(area.left_bottom(), Align2::LEFT_BOTTOM, t.started), (area.right_bottom(), Align2::RIGHT_BOTTOM, t.deadline)]
    {
        let time = DateTime::<Local>::from(time).format("%H:%M:%S").to_string();
        paint.text(at + vec2(0.0, 3.0), align, time, regular(SMALL), p.muted);
    }
}

fn cross_icon(c: Pos2, s: Stroke) -> Vec<Shape> {
    let d = vec2(4.5, 4.5);
    vec![Shape::line_segment([c - d, c + d], s), Shape::line_segment([c - d.rot90(), c + d.rot90()], s)]
}

fn hourglass_icon(c: Pos2, s: Stroke) -> Vec<Shape> {
    let at = |x: f32, y: f32| c + vec2(x, y);
    vec![
        Shape::line_segment([at(-7.0, -9.0), at(7.0, -9.0)], s),
        Shape::line_segment([at(-7.0, 9.0), at(7.0, 9.0)], s),
        Shape::line(vec![at(-5.0, -9.0), at(-5.0, -5.0), at(5.0, 5.0), at(5.0, 9.0)], s),
        Shape::line(vec![at(5.0, -9.0), at(5.0, -5.0), at(-5.0, 5.0), at(-5.0, 9.0)], s),
    ]
}

fn clock_icon(c: Pos2, s: Stroke) -> Vec<Shape> {
    vec![Shape::circle_stroke(c, 8.5, s), Shape::line(vec![c - vec2(0.0, 5.0), c, c + vec2(4.0, 2.5)], s)]
}

fn pulse_icon(c: Pos2, s: Stroke) -> Vec<Shape> {
    let points = [(-9.0, 1.0), (-5.0, 1.0), (-2.0, -7.0), (2.0, 7.0), (5.0, 1.0), (9.0, 1.0)];
    vec![Shape::line(points.map(|(x, y)| c + vec2(x, y)).to_vec(), s)]
}

fn gear_icon(c: Pos2, s: Stroke) -> Vec<Shape> {
    // Eight teeth of four points each.
    let outline = (0..32).map(|i| {
        let radius = if i % 4 < 2 { 9.0 } else { 6.5 };
        c + radius * Vec2::angled((i as f32 + 0.5) * TAU / 32.0)
    });
    vec![Shape::closed_line(outline.collect(), s), Shape::circle_stroke(c, 2.8, s)]
}

/// The symbol of the app icon.
/// assets/logo.svg without its background: a power symbol that is also a clock running down.
fn logo(c: Pos2, p: &Palette) -> Vec<Shape> {
    let arc = |from: f32, to: f32, color: Color32| {
        let points = (0..=40).map(|i| c + 10.0 * Vec2::angled((from + (to - from) * i as f32 / 40.0 - 0.25) * TAU));
        Shape::line(points.collect(), Stroke::new(3.0, color))
    };
    vec![
        arc(0.1, 0.33, p.warn.gamma_multiply(0.35)),
        arc(0.33, 0.9, p.warn),
        Shape::line(vec![c - vec2(0.0, 13.0), c, c + vec2(4.7, 3.3)], Stroke::new(3.0, p.text)),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Days, TimeZone};

    #[test]
    fn steps() {
        assert_eq!(stepped(60, 5, 5999, false), 65);
        assert_eq!(stepped(58, 5, 5999, false), 60);
        assert_eq!(stepped(58, -5, 5999, false), 55);
        assert_eq!(stepped(58, 60, 5999, false), 118);
        assert_eq!(stepped(3, -5, 5999, false), 0);
        assert_eq!(stepped(5990, 60, 5999, false), 5999);
        assert_eq!(stepped(1438, 5, 1439, true), 0);
        assert_eq!(stepped(0, -5, 1439, true), 1435);
        assert_eq!(stepped(61, 0, 5999, false), 61);
    }

    #[test]
    fn times_name_the_day() {
        let now = Local.with_ymd_and_hms(2026, 6, 10, 22, 0, 0).unwrap();
        let at = |days| now.checked_add_days(Days::new(days)).unwrap();
        assert_eq!(until_text(Lang::De, at(0), now), "bis 22:00");
        assert_eq!(until_text(Lang::En, at(1), now), "until tomorrow 22:00");
        assert_eq!(until_text(Lang::De, at(2), now), "bis 12.06. 22:00");
        assert_eq!(day_text(Lang::De, at(0), now), "heute");
        assert_eq!(span_text(Duration::from_secs(3601)), "1 h 1 min");
        assert_eq!(span_text(Duration::from_secs(5)), "1 min");
    }
}
