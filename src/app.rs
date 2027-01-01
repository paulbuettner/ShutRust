//! The window.

use std::{
    env, fs,
    path::Path,
    sync::Arc,
    time::{Duration, SystemTime},
};

use chrono::{DateTime, Local, NaiveTime, Timelike};
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, DragValue, FontData, FontDefinitions, FontFamily, FontId, Key, Label,
    Layout, Pos2, Rect, Response, RichText, Sense, Shape, Stroke, StrokeKind, TextStyle, Ui, UiBuilder, Vec2,
    ViewportCommand, WidgetInfo, WindowLevel, accesskit::Role, pos2, vec2,
};

use crate::{
    Notice, Shared,
    settings::{Lang, Settings, Theme},
    timer::{Action, Command, MAX_DURATION, Timer, WARN_BEFORE, When, format_remaining},
    win::{self, Window},
};

const TITLE: &str = "P's Shutdown Timer";
const WIDTH: f32 = 400.0;
const HEIGHT: f32 = 610.0;
const MARGIN: f32 = 20.0;
/// Usable width.
const INNER: f32 = WIDTH - 2.0 * MARGIN;
const GAP: f32 = 6.0;
const SMALL: f32 = 12.5;
const BODY: f32 = 14.0;
const DIGITS: &str = "digits";
/// Minutes that start a timer with one click.
const PRESETS: [&[u32]; 2] = [&[1, 5, 10, 15, 30], &[60, 90, 120, 180, 240, 300]];

/// All text colours reach 4.5:1 on `bg` and `surface`, `muted` also serves as control outline.
struct Palette {
    bg: Color32,
    surface: Color32,
    hover: Color32,
    /// The chosen part of a `segmented` control.
    selected: Color32,
    border: Color32,
    text: Color32,
    muted: Color32,
    accent: Color32,
    on_accent: Color32,
    warn: Color32,
}

const DARK: Palette = Palette {
    bg: Color32::from_rgb(0x1E, 0x21, 0x24),
    surface: Color32::from_rgb(0x2A, 0x2E, 0x32),
    hover: Color32::from_rgb(0x33, 0x38, 0x3D),
    selected: Color32::from_rgb(0x1E, 0x21, 0x24),
    border: Color32::from_rgb(0x3E, 0x44, 0x4A),
    text: Color32::from_rgb(0xEE, 0xF0, 0xF1),
    muted: Color32::from_rgb(0xA6, 0xAE, 0xB5),
    accent: Color32::from_rgb(0x5F, 0xBB, 0xC4),
    on_accent: Color32::from_rgb(0x0B, 0x22, 0x26),
    warn: Color32::from_rgb(0xF2, 0xA3, 0x4B),
};

const LIGHT: Palette = Palette {
    bg: Color32::from_rgb(0xF3, 0xF5, 0xF6),
    surface: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    hover: Color32::from_rgb(0xE4, 0xE8, 0xEB),
    selected: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    border: Color32::from_rgb(0xD0, 0xD6, 0xDA),
    text: Color32::from_rgb(0x1A, 0x1E, 0x21),
    muted: Color32::from_rgb(0x56, 0x60, 0x68),
    accent: Color32::from_rgb(0x0C, 0x6B, 0x78),
    on_accent: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    warn: Color32::from_rgb(0xA8, 0x4B, 0x00),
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
    /// eframe always shows the window after its first frame; it is hidden again right after.
    hide_first: bool,
    /// Mouse wheel steps not yet used.
    wheel: f32,
    height: f32,
}

pub fn run(shared: Shared, hidden: bool) -> eframe::Result {
    let level = if shared.settings().always_on_top { WindowLevel::AlwaysOnTop } else { WindowLevel::Normal };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([WIDTH, HEIGHT])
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
                hide_first: hidden,
                wheel: 0.0,
                height: HEIGHT,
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

fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}

fn regular(size: f32) -> FontId {
    FontId::proportional(size)
}

fn set_style(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    let dir = env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    for (family, file) in
        [(FontFamily::Proportional, "segoeui.ttf"), (FontFamily::Name("semibold".into()), "seguisb.ttf")]
    {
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
        style.spacing.item_spacing = vec2(GAP, 0.0);
        style.text_styles.insert(TextStyle::Name(DIGITS.into()), semibold(38.0));
        style.drag_value_text_style = TextStyle::Name(DIGITS.into());
        let v = &mut style.visuals;
        v.panel_fill = p.bg;
        v.override_text_color = Some(p.text);
        v.text_edit_bg_color = Some(Color32::TRANSPARENT);
        v.selection.bg_fill = p.accent.gamma_multiply(0.35);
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
        if self.hide_first && ctx.cumulative_pass_nr() > 0 {
            if visible(frame) {
                self.shared.with_window(Window::hide);
            } else {
                // Only now, as hiding is asynchronous.
                self.shared.with_window(|w| w.cloak(false));
                self.hide_first = false;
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
        let area = ui.max_rect().shrink2(vec2(MARGIN, 16.0));
        ui.scope_builder(UiBuilder::new().max_rect(area).layout(Layout::top_down(Align::Min)), |ui| {
            let banner = self.banner(ui);
            // The window grows by the banner, so nothing is covered.
            let height = (HEIGHT + banner).ceil();
            if height != self.height {
                self.height = height;
                ui.ctx().send_viewport_cmd(ViewportCommand::InnerSize(vec2(WIDTH, height)));
            }
            match (self.settings, timer) {
                (Some(autostart), _) => self.settings_view(ui, autostart),
                (None, Some(t)) => self.running_view(ui, &t, now),
                (None, None) => self.idle_view(ui, now),
            }
        });

        if self.hide_first {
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
        if self.shared.engine.timer().is_some() {
            self.save();
        }
        if s.hide_on_start && !s.always_on_top && self.shared.notice().is_none() {
            self.shared.with_window(Window::hide);
        }
    }

    /// Returns the height it takes up.
    fn banner(&self, ui: &mut Ui) -> f32 {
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
        let galley = ui.painter().layout(text.clone(), regular(SMALL), p.text, INNER - 60.0);
        let height = galley.size().y.max(20.0) + 20.0;
        let (rect, r) = ui.allocate_exact_size(vec2(INNER, height), Sense::hover());
        r.widget_info(|| WidgetInfo::labeled(Role::Alert, true, &text));
        ui.painter().rect(rect, 6.0, p.surface, Stroke::new(1.0, p.warn), StrokeKind::Inside);
        ui.painter().galley(pos2(rect.left() + 14.0, rect.center().y - galley.size().y / 2.0), galley, p.text);
        let close = Rect::from_center_size(pos2(rect.right() - 22.0, rect.center().y), Vec2::splat(28.0));
        if icon_button(ui, close, lang.pick("Meldung schließen", "Dismiss message"), |c, s| {
            let d = 4.5;
            vec![
                Shape::line_segment([c - vec2(d, d), c + vec2(d, d)], s),
                Shape::line_segment([c - vec2(d, -d), c + vec2(d, -d)], s),
            ]
        })
        .clicked()
        {
            self.shared.set_notice(None);
            ui.ctx().request_repaint();
        }
        ui.add_space(12.0);
        height + 12.0
    }

    fn gear(&mut self, ui: &mut Ui, rect: Rect) {
        if icon_button(ui, rect, self.lang().pick("Einstellungen", "Settings"), gear_icon).clicked() {
            self.settings = Some(win::autostart_enabled());
        }
    }

    fn idle_view(&mut self, ui: &mut Ui, now: DateTime<Local>) {
        let (p, lang) = (palette(ui), self.lang());
        let focused = ui.memory(|m| m.focused());

        ui.horizontal(|ui| {
            let modes = [(false, lang.pick("Dauer", "Duration")), (true, lang.pick("Uhrzeit", "Time of day"))];
            segmented(
                ui,
                INNER - 34.0 - 2.0 * GAP,
                lang.pick("Zeit wählen als", "Set time as"),
                &modes,
                &mut self.by_clock,
            );
            let (rect, _) = ui.allocate_exact_size(vec2(GAP + 34.0, 34.0), Sense::hover());
            self.gear(ui, Rect::from_min_max(rect.min + vec2(GAP, 0.0), rect.max));
        });
        ui.add_space(12.0);

        let dial = dial(ui, 208.0, None, p.muted);
        let typing = self.time_fields(ui, dial, lang);
        let when = if self.by_clock {
            When::At(NaiveTime::from_num_seconds_from_midnight_opt(self.clock * 60, 0).unwrap_or_default())
        } else {
            When::In(Duration::from_secs(60 * u64::from(self.shared.settings().minutes)))
        };
        let deadline = when.deadline(now);
        let caption = match deadline {
            Some(at) if self.by_clock => in_text(at, now.into()),
            Some(at) => until_text(lang, at.into(), now),
            None => lang.pick("Zeit einstellen", "Set a time").into(),
        };
        center_label(ui, dial.center() + vec2(0.0, 54.0), &caption, regular(BODY), p.muted);
        ui.add_space(12.0);

        heading(ui, lang.pick("Sofort starten", "Start right away"));
        for row in PRESETS {
            let width = (INNER - GAP * (row.len() - 1) as f32) / row.len() as f32;
            ui.horizontal(|ui| {
                for &minutes in row {
                    let (text, name) = preset_text(lang, minutes);
                    if button(ui, vec2(width, 30.0), &text, &name, false) {
                        self.shared.settings().minutes = minutes;
                        self.start(When::In(Duration::from_secs(60 * u64::from(minutes))));
                    }
                }
            });
            ui.add_space(GAP);
        }
        ui.add_space(8.0);

        heading(ui, lang.pick("Aktion", "Action"));
        let (mut action, mut force) = {
            let s = self.shared.settings();
            (s.action, s.force)
        };
        for row in Action::ALL.chunks(2) {
            ui.horizontal(|ui| {
                for &a in row {
                    if radio(ui, vec2((INNER - GAP) / 2.0, 28.0), lang.action(a), action == a) {
                        action = a;
                    }
                }
            });
        }
        ui.add_space(6.0);
        ui.add_enabled_ui(action.can_force(), |ui| {
            let mut on = force && action.can_force();
            let (title, hint) = (
                lang.pick("Apps zwangsweise schließen", "Force apps to close"),
                lang.pick("Nicht gespeicherte Daten gehen verloren.", "Unsaved work is lost."),
            );
            if switch(ui, title, hint, &mut on) {
                force = on;
            }
        });
        {
            let mut s = self.shared.settings();
            (s.action, s.force) = (action, force);
        }

        // Enter starts unless it belongs to another focused control; held keys do not count.
        let enter = ui.input(|i| {
            i.events.iter().any(|e| matches!(e, egui::Event::Key { key: Key::Enter, pressed: true, repeat: false, .. }))
        }) && (focused.is_none() || typing);
        let rect = Rect::from_min_size(pos2(ui.max_rect().left(), ui.max_rect().bottom() - 42.0), vec2(INNER, 42.0));
        ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
            ui.add_enabled_ui(deadline.is_some(), |ui| {
                let text = lang.pick("Starten", "Start");
                if button(ui, rect.size(), text, text, true) || (enter && deadline.is_some()) {
                    self.start(when);
                }
            });
        });
    }

    /// Hour and minute inside the dial. True while one of them has the keyboard.
    fn time_fields(&mut self, ui: &mut Ui, dial: Rect, lang: Lang) -> bool {
        let p = palette(ui);
        let old = if self.by_clock { self.clock } else { self.shared.settings().minutes };
        let max = if self.by_clock { 24 * 60 - 1 } else { (MAX_DURATION.as_secs() / 60) as u32 };
        let (mut h, mut m) = (old.min(max) / 60, old.min(max) % 60);
        let center = dial.center() - vec2(0.0, 14.0);
        ui.painter().text(center - vec2(0.0, 3.0), Align2::CENTER_CENTER, ":", semibold(34.0), p.muted);

        let mut step = 0;
        let mut typing = false;
        let fields = [
            (&mut h, max / 60, 60, -1.0, "h", lang.pick("Stunden", "Hours")),
            (&mut m, 59, 5, 1.0, "min", lang.pick("Minuten", "Minutes")),
        ];
        for (value, field_max, size, side, unit, name) in fields {
            let rect = Rect::from_center_size(center + vec2(side * 43.0, 0.0), vec2(66.0, 58.0));
            let pad = if size == 5 || self.by_clock { 2 } else { 1 };
            let units = if self.by_clock { 0.0 } else { 12.0 };
            let digits = Rect::from_min_max(rect.min, rect.max - vec2(0.0, units));
            let r = ui.place(
                digits,
                DragValue::new(value)
                    .range(0..=field_max)
                    .speed(0.1)
                    .custom_formatter(move |v, _| format!("{v:0pad$}"))
                    .clip_text(true)
                    .min_size(digits.size()),
            );
            typing |= r.has_focus() || r.lost_focus();
            let stroke = if r.has_focus() {
                Stroke::new(2.0, p.accent)
            } else {
                Stroke::new(1.0, if r.hovered() { p.muted } else { p.border })
            };
            ui.painter().rect_stroke(rect, 6.0, stroke, StrokeKind::Inside);
            r.accessible_name(name);
            if !self.by_clock {
                let at = rect.center_bottom() - vec2(0.0, 10.0);
                ui.painter().text(at, Align2::CENTER_CENTER, unit, regular(10.5), p.muted);
            }

            for (direction, what) in [(1, lang.pick("mehr", "more")), (-1, lang.pick("weniger", "less"))] {
                let y = rect.center().y - direction as f32 * (rect.height() / 2.0 + 12.0);
                let at = Rect::from_center_size(pos2(rect.center().x, y), vec2(44.0, 22.0));
                // Not a tab stop: the arrow keys do the same in the field.
                if icon_button_sense(ui, at, &format!("{name}: {what}"), Sense::CLICK, |c, s| {
                    let d = direction as f32 * 2.5;
                    vec![Shape::line(vec![c + vec2(-5.0, d), c - vec2(0.0, d), c + vec2(5.0, d)], s)]
                })
                .clicked()
                {
                    step = direction * size;
                }
            }
            if ui.rect_contains_pointer(rect.expand2(vec2(0.0, 24.0))) {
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

    fn running_view(&mut self, ui: &mut Ui, t: &Timer, now: DateTime<Local>) {
        let (p, lang) = (palette(ui), self.lang());
        let left = t.remaining(now.into());
        let urgent = left <= WARN_BEFORE;
        let (header, _) = ui.allocate_exact_size(vec2(INNER, 34.0), Sense::hover());
        self.gear(ui, Rect::from_min_max(header.right_top() - vec2(34.0, 0.0), header.max));
        ui.add_space(34.0);

        let color = if urgent { p.warn } else { p.accent };
        let dial = dial(ui, 240.0, Some(t.fraction_left(now.into())), color);
        let text = if urgent { p.warn } else { p.text };
        center_label(ui, dial.center() - vec2(0.0, 6.0), &format_remaining(left), semibold(48.0), text);
        center_label(
            ui,
            dial.center() + vec2(0.0, 36.0),
            &until_text(lang, t.deadline.into(), now),
            regular(BODY),
            p.muted,
        );
        ui.add_space(26.0);

        let (rect, _) = ui.allocate_exact_size(vec2(INNER, 48.0), Sense::hover());
        center_label(ui, rect.center_top() + vec2(0.0, 12.0), lang.action(t.action), semibold(20.0), p.text);
        if t.force && t.action.can_force() {
            let text = lang.pick("Apps werden zwangsweise geschlossen", "Apps will be forced to close");
            center_label(ui, rect.center_top() + vec2(0.0, 36.0), text, regular(SMALL), p.muted);
        }

        let bottom = ui.max_rect().bottom();
        let rect = Rect::from_min_size(pos2(ui.max_rect().left(), bottom - 110.0), vec2(INNER, 110.0));
        ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
            heading(ui, lang.pick("Verschieben", "Postpone"));
            ui.horizontal(|ui| {
                for minutes in [5, 15, 30] {
                    let text = format!("+{minutes} min");
                    let name = format!(
                        "{} {minutes} {}",
                        lang.pick("Verschieben um", "Postpone by"),
                        lang.pick("Minuten", "minutes")
                    );
                    if button(ui, vec2((INNER - 2.0 * GAP) / 3.0, 34.0), &text, &name, false) {
                        self.shared.run(Command::Add(Duration::from_secs(60 * minutes)));
                    }
                }
            });
            ui.add_space(12.0);
            let text = lang.pick("Timer abbrechen", "Cancel timer");
            if button(ui, vec2(INNER, 42.0), text, text, false) {
                self.shared.run(Command::Cancel);
            }
        });
    }

    fn settings_view(&mut self, ui: &mut Ui, mut autostart: bool) {
        let (p, old) = (palette(ui), self.shared.settings().clone());
        let (lang, mut s) = (old.lang, old.clone());
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::hover());
            let back = icon_button(ui, rect, lang.pick("Zurück", "Back"), |c, s| {
                vec![Shape::line(vec![c + vec2(2.5, -5.0), c - vec2(2.5, 0.0), c + vec2(2.5, 5.0)], s)]
            });
            if back.clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                self.settings = None;
                ui.ctx().request_repaint();
            }
            ui.add(
                Label::new(RichText::new(lang.pick("Einstellungen", "Settings")).font(semibold(18.0)))
                    .selectable(false),
            );
        });
        ui.add_space(18.0);

        let name = lang.pick("Sprache", "Language");
        heading(ui, name);
        segmented(ui, INNER, name, &[(Lang::De, "Deutsch"), (Lang::En, "English")], &mut s.lang);
        ui.add_space(18.0);

        let name = lang.pick("Darstellung", "Appearance");
        heading(ui, name);
        let themes = [
            (Theme::System, lang.pick("Wie Windows", "Like Windows")),
            (Theme::Dark, lang.pick("Dunkel", "Dark")),
            (Theme::Light, lang.pick("Hell", "Light")),
        ];
        segmented(ui, INNER, name, &themes, &mut s.theme);
        ui.add_space(18.0);

        heading(ui, lang.pick("Fenster", "Window"));
        switch(
            ui,
            lang.pick("Immer im Vordergrund", "Always on top"),
            lang.pick("Bleibt vor allen anderen Fenstern.", "Stays in front of all other windows."),
            &mut s.always_on_top,
        );
        ui.add_space(4.0);
        ui.add_enabled_ui(!s.always_on_top, |ui| {
            switch(
                ui,
                lang.pick("Nach dem Starten ausblenden", "Hide after starting"),
                lang.pick("Der Timer läuft im Infobereich weiter.", "The timer keeps running in the tray."),
                &mut s.hide_on_start,
            );
        });
        ui.add_space(4.0);
        if switch(
            ui,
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

        let at = ui.max_rect().left_bottom() - vec2(0.0, 8.0);
        let about = concat!("P's Shutdown Timer ", env!("CARGO_PKG_VERSION"));
        ui.painter().text(at, Align2::LEFT_CENTER, about, regular(SMALL), p.muted);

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
    let time = at.format("%H:%M");
    let until = lang.pick("bis", "until");
    match (at.date_naive() - now.date_naive()).num_days() {
        0 => format!("{until} {time}"),
        1 => format!("{until} {} {time}", lang.pick("morgen", "tomorrow")),
        _ => format!("{until} {} {time}", at.format(lang.pick("%d.%m.", "%d %b"))),
    }
}

fn in_text(at: SystemTime, now: SystemTime) -> String {
    let minutes = at.duration_since(now).unwrap_or_default().as_secs().div_ceil(60);
    let (h, m) = (minutes / 60, minutes % 60);
    if h == 0 { format!("in {m} min") } else { format!("in {h} h {m} min") }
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

fn heading(ui: &mut Ui, text: &str) {
    let (rect, r) = ui.allocate_exact_size(vec2(INNER, 22.0), Sense::hover());
    r.widget_info(|| WidgetInfo::labeled(Role::Label, true, text));
    ui.painter().text(rect.left_top() + vec2(0.0, 7.0), Align2::LEFT_CENTER, text, regular(SMALL), palette(ui).muted);
}

fn center_label(ui: &mut Ui, center: Pos2, text: &str, font: FontId, color: Color32) {
    let rect = Rect::from_center_size(center, vec2(INNER, 1.3 * font.size));
    ui.place(rect, Label::new(RichText::new(text).font(font).color(color)).selectable(false).extend());
}

/// Reaches into the margin, so the content itself lines up with everything else.
fn row_hover(ui: &Ui, r: &Response) {
    if r.hovered() {
        ui.painter().rect_filled(r.rect.expand2(vec2(6.0, 0.0)), 5.0, palette(ui).hover);
    }
}

fn focus_ring(ui: &Ui, r: &Response, radius: f32) {
    if r.has_focus() {
        let p = palette(ui);
        ui.painter().rect_stroke(r.rect, radius, Stroke::new(1.0, p.bg), StrokeKind::Outside);
        ui.painter().rect_stroke(r.rect.expand(1.0), radius + 1.0, Stroke::new(2.0, p.text), StrokeKind::Outside);
    }
}

/// True if clicked. The second half of a double click is ignored: it would hit the button that
/// took this one's place, such as Cancel after Start.
fn button(ui: &mut Ui, size: Vec2, text: &str, name: &str, primary: bool) -> bool {
    let p = palette(ui);
    let (rect, r) = ui.allocate_exact_size(size, Sense::click());
    r.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), name));
    let (fill, color, font) = match (primary, ui.is_enabled()) {
        (true, true) => (p.accent, p.on_accent, semibold(15.0)),
        (true, false) => (p.hover, p.text, semibold(15.0)),
        _ => (if r.hovered() { p.hover } else { p.surface }, p.text, regular(BODY)),
    };
    let fill = if primary && r.hovered() { fill.lerp_to_gamma(p.text, 0.12) } else { fill };
    let fill = if r.is_pointer_button_down_on() { fill.lerp_to_gamma(p.bg, 0.3) } else { fill };
    let stroke = if primary { Stroke::NONE } else { Stroke::new(1.0, p.border) };
    ui.painter().rect(rect, 6.0, fill, stroke, StrokeKind::Inside);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, font, color);
    focus_ring(ui, &r, 6.0);
    r.clicked() && !r.double_clicked() && !r.triple_clicked()
}

fn icon_button(ui: &mut Ui, rect: Rect, name: &str, draw: impl FnOnce(Pos2, Stroke) -> Vec<Shape>) -> Response {
    icon_button_sense(ui, rect, name, Sense::click(), draw).on_hover_text(name)
}

fn icon_button_sense(
    ui: &mut Ui,
    rect: Rect,
    name: &str,
    sense: Sense,
    draw: impl FnOnce(Pos2, Stroke) -> Vec<Shape>,
) -> Response {
    let p = palette(ui);
    let r = ui.interact(rect, ui.scope_id().with(name), sense);
    r.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), name));
    if r.hovered() {
        ui.painter().rect_filled(rect, 6.0, p.hover);
    }
    let color = if r.hovered() { p.text } else { p.muted };
    ui.painter().extend(draw(rect.center(), Stroke::new(1.6, color)));
    focus_ring(ui, &r, 6.0);
    r
}

fn gear_icon(center: Pos2, stroke: Stroke) -> Vec<Shape> {
    let teeth = (0..8).map(|i| {
        let dir = Vec2::angled(i as f32 * std::f32::consts::TAU / 8.0);
        Shape::line_segment([center + dir * 6.0, center + dir * 8.5], Stroke::new(3.0, stroke.color))
    });
    teeth.chain([Shape::circle_stroke(center, 5.2, Stroke::new(2.6, stroke.color))]).collect()
}

/// A row of options of which one is chosen.
fn segmented<T: Copy + PartialEq>(ui: &mut Ui, width: f32, group: &str, options: &[(T, &str)], value: &mut T) {
    let p = palette(ui);
    let (outer, _) = ui.allocate_exact_size(vec2(width, 34.0), Sense::hover());
    ui.painter().rect_filled(outer, 7.0, p.hover);
    let each = (width - 6.0) / options.len() as f32;
    for (i, &(option, text)) in options.iter().enumerate() {
        let rect = Rect::from_min_size(outer.min + vec2(3.0 + i as f32 * each, 3.0), vec2(each, 28.0));
        let r = ui.interact(rect, ui.scope_id().with((group, i)), Sense::click());
        if r.clicked() {
            *value = option;
            ui.ctx().request_repaint();
        }
        let on = *value == option;
        r.widget_info(|| WidgetInfo::selected(Role::RadioButton, ui.is_enabled(), on, format!("{group}: {text}")));
        if on {
            ui.painter().rect(rect, 5.0, p.selected, Stroke::new(1.0, p.border), StrokeKind::Inside);
            let line = Rect::from_center_size(rect.center_bottom() - vec2(0.0, 2.5), vec2(20.0, 3.0));
            ui.painter().rect_filled(line, 1.5, p.accent);
        }
        let font = if on { semibold(BODY) } else { regular(BODY) };
        let color = if on || r.hovered() { p.text } else { p.muted };
        ui.painter().text(rect.center() - vec2(0.0, 1.0), Align2::CENTER_CENTER, text, font, color);
        focus_ring(ui, &r, 5.0);
    }
}

fn radio(ui: &mut Ui, size: Vec2, text: &str, on: bool) -> bool {
    let p = palette(ui);
    let (rect, r) = ui.allocate_exact_size(size, Sense::click());
    r.widget_info(|| WidgetInfo::selected(Role::RadioButton, ui.is_enabled(), on, text));
    row_hover(ui, &r);
    let dot = pos2(rect.left() + 8.0, rect.center().y);
    if on {
        ui.painter().circle(dot, 5.5, p.surface, Stroke::new(4.5, p.accent));
    } else {
        ui.painter().circle(dot, 7.0, p.surface, Stroke::new(1.2, p.muted));
    }
    let font = if on { semibold(BODY) } else { regular(BODY) };
    ui.painter().text(dot + vec2(16.0, 0.0), Align2::LEFT_CENTER, text, font, p.text);
    focus_ring(ui, &r, 5.0);
    r.clicked()
}

/// A labelled on/off switch over the full width. True if it was changed.
fn switch(ui: &mut Ui, title: &str, hint: &str, on: &mut bool) -> bool {
    let p = palette(ui);
    let (rect, r) = ui.allocate_exact_size(vec2(INNER, 42.0), Sense::click());
    if r.clicked() {
        *on = !*on;
    }
    r.widget_info(|| WidgetInfo::selected(Role::Switch, ui.is_enabled(), *on, format!("{title}. {hint}")));
    row_hover(ui, &r);
    let left = rect.left();
    ui.painter().text(pos2(left, rect.top() + 13.0), Align2::LEFT_CENTER, title, regular(BODY), p.text);
    ui.painter().text(pos2(left, rect.top() + 30.0), Align2::LEFT_CENTER, hint, regular(SMALL), p.muted);
    let track = Rect::from_center_size(pos2(rect.right() - 20.0, rect.center().y), vec2(40.0, 20.0));
    let knob = |side: f32| track.center() + vec2(side * 10.0, 0.0);
    if *on {
        ui.painter().rect_filled(track, CornerRadius::same(10), p.accent);
        ui.painter().circle_filled(knob(1.0), 6.5, p.on_accent);
    } else {
        ui.painter().rect(track, CornerRadius::same(10), p.surface, Stroke::new(1.2, p.muted), StrokeKind::Inside);
        ui.painter().circle_filled(knob(-1.0), 5.5, p.muted);
    }
    focus_ring(ui, &r, 5.0);
    r.clicked()
}

/// The power symbol of the app icon as a dial: the arc is the time left, emptied clockwise.
fn dial(ui: &mut Ui, size: f32, left: Option<f32>, color: Color32) -> Rect {
    const WIDTH: f32 = 7.0;
    let p = palette(ui);
    let (row, _) = ui.allocate_exact_size(vec2(INNER, size), Sense::hover());
    let rect = Rect::from_center_size(row.center(), Vec2::splat(size));
    let (center, radius) = (rect.center(), (size - WIDTH) / 2.0);
    // Turns from 12 o'clock.
    let gap = 0.045;
    let point = |turn: f32| center + radius * Vec2::angled((turn - 0.25) * std::f32::consts::TAU);
    let arc = |from: f32, color: Color32| {
        let to = 1.0 - gap;
        let points: Vec<Pos2> = (0..=120).map(|i| point(from + (to - from) * i as f32 / 120.0)).collect();
        for end in [from, to] {
            ui.painter().circle_filled(point(end), WIDTH / 2.0, color);
        }
        ui.painter().line(points, Stroke::new(WIDTH, color));
    };
    arc(gap, p.border);
    if let Some(left) = left.filter(|l| *l > 0.0) {
        arc(1.0 - gap - left * (1.0 - 2.0 * gap), color);
    }
    let top = center - vec2(0.0, radius);
    let bar = Rect::from_center_size(top + vec2(0.0, 7.0), vec2(WIDTH, 22.0));
    ui.painter().rect_filled(bar, WIDTH / 2.0, color);
    rect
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
        assert_eq!(in_text((now + Duration::from_secs(3601)).into(), now.into()), "in 1 h 1 min");
    }
}
