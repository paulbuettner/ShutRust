//! Pure timer logic: no UI, no Windows calls.

use std::{
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, SystemTime},
};

use chrono::{DateTime, Days, Local, NaiveTime};
use serde::{Deserialize, Serialize};

/// How long before the deadline the user gets a last warning.
pub const WARN_BEFORE: Duration = Duration::from_secs(60);
/// A deadline missed by more than this (PC was asleep) is dropped instead of
/// shutting the PC down the moment it wakes up.
const GRACE: Duration = Duration::from_secs(30);
pub const MAX_DURATION: Duration = Duration::from_secs(99 * 3600 + 59 * 60);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Action {
    #[default]
    Shutdown,
    Restart,
    Sleep,
    Hibernate,
    SignOut,
}

impl Action {
    pub const ALL: [Self; 5] = [Self::Shutdown, Self::Restart, Self::Sleep, Self::Hibernate, Self::SignOut];

    /// Whether "force apps to close" has any effect for this action.
    pub fn can_force(self) -> bool {
        matches!(self, Self::Shutdown | Self::Restart | Self::SignOut)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum When {
    In(Duration),
    At(NaiveTime),
}

impl When {
    /// `At` means the next time the clock shows that time, today or tomorrow.
    pub fn deadline(self, now: DateTime<Local>) -> Option<SystemTime> {
        match self {
            Self::In(d) if d.is_zero() || d > MAX_DURATION => None,
            Self::In(d) => Some(SystemTime::from(now) + d),
            Self::At(time) => [0, 1]
                .into_iter()
                .filter_map(|days| {
                    let day = now.date_naive().checked_add_days(Days::new(days))?;
                    day.and_time(time).and_local_timezone(Local).earliest()
                })
                .find(|at| *at > now)
                .map(SystemTime::from),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Timer {
    pub started: SystemTime,
    pub deadline: SystemTime,
    pub action: Action,
    pub force: bool,
    /// Counts down a duration, as opposed to waiting for a time of day.
    counts_down: bool,
    warned: bool,
}

impl Timer {
    pub fn remaining(&self, now: SystemTime) -> Duration {
        self.deadline.duration_since(now).unwrap_or_default()
    }

    /// Share of the time still left, 1.0 to 0.0.
    pub fn fraction_left(&self, now: SystemTime) -> f32 {
        let total = self.deadline.duration_since(self.started).unwrap_or_default();
        if total.is_zero() { 0.0 } else { (self.remaining(now).as_secs_f32() / total.as_secs_f32()).min(1.0) }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// The last minute has begun.
    Warn,
    /// Carry out the action now; the timer is already cleared.
    Fire(Timer),
    /// The PC slept through the deadline; the timer is cleared, nothing happens.
    Missed,
}

/// The one running timer, shared by the UI, tray, pipe and worker threads.
#[derive(Clone, Default)]
pub struct Engine(Arc<Mutex<Option<Timer>>>);

impl Engine {
    fn lock(&self) -> MutexGuard<'_, Option<Timer>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn timer(&self) -> Option<Timer> {
        *self.lock()
    }

    /// Replaces any running timer. False if `when` is zero or too long.
    pub fn start(&self, when: When, action: Action, force: bool) -> bool {
        let now = Local::now();
        let Some(deadline) = when.deadline(now) else { return false };
        let started = SystemTime::from(now);
        let warned = deadline <= started + WARN_BEFORE;
        *self.lock() =
            Some(Timer { started, deadline, action, force, counts_down: matches!(when, When::In(_)), warned });
        true
    }

    /// Postpones the running timer. False if none is running or it would get too long.
    pub fn add(&self, extra: Duration) -> bool {
        let mut timer = self.lock();
        let Some(t) = timer.as_mut() else { return false };
        let now = SystemTime::now();
        if t.remaining(now) + extra > MAX_DURATION {
            return false;
        }
        t.deadline += extra;
        t.warned = t.remaining(now) <= WARN_BEFORE;
        true
    }

    /// True if a timer was running.
    pub fn cancel(&self) -> bool {
        self.lock().take().is_some()
    }

    /// Moves a countdown along when the PC's clock was set from `expected` to `now`.
    pub fn follow_clock(&self, expected: SystemTime, now: SystemTime) {
        const TOLERANCE: Duration = Duration::from_secs(5);
        let shift = |t: SystemTime| match now.duration_since(expected) {
            Ok(ahead) => t + ahead,
            Err(behind) => t - behind.duration(),
        };
        let off = now.duration_since(expected).unwrap_or_else(|e| e.duration());
        if let Some(t) = self.lock().as_mut().filter(|t| t.counts_down && off > TOLERANCE) {
            (t.started, t.deadline) = (shift(t.started), shift(t.deadline));
        }
    }

    /// Called a few times per second by the worker thread.
    pub fn tick(&self, now: SystemTime) -> Option<Event> {
        let mut timer = self.lock();
        let t = timer.as_mut()?;
        if let Ok(late) = now.duration_since(t.deadline) {
            let t = timer.take()?;
            return Some(if late > GRACE { Event::Missed } else { Event::Fire(t) });
        }
        if !t.warned && t.remaining(now) <= WARN_BEFORE {
            t.warned = true;
            return Some(Event::Warn);
        }
        None
    }
}

/// `1:05:09` or `05:09`, rounded up so a fresh 5 min timer reads `05:00`.
pub fn format_remaining(d: Duration) -> String {
    let s = d.as_millis().div_ceil(1000);
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m:02}:{s:02}") }
}

/// Accepts `90` (minutes), `45s`, `90m`, `2h`, `1h30`, `1h30m`, `1:30` (h:mm).
pub fn parse_duration(text: &str) -> Option<Duration> {
    let text = text.trim().to_ascii_lowercase();
    if let Some((h, m)) = text.split_once(':') {
        let m: u64 = digits(m)?;
        return (m < 60).then(|| seconds(digits(h)?, m, 0)).flatten();
    }
    let (mut h, mut m, mut s) = (None, None, None);
    let mut rest = text.as_str();
    while !rest.is_empty() {
        let end = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
        let value = digits(&rest[..end])?;
        let unit = rest[end..].chars().next();
        let (slot, free) = match unit {
            Some('h') => (&mut h, m.is_none() && s.is_none()),
            Some('m') | None => (&mut m, s.is_none()),
            Some('s') => (&mut s, true),
            _ => return None,
        };
        if !free || slot.replace(value).is_some() {
            return None;
        }
        rest = &rest[end + unit.map_or(0, char::len_utf8)..];
    }
    if h.is_none() && m.is_none() && s.is_none() {
        return None;
    }
    seconds(h.unwrap_or(0), m.unwrap_or(0), s.unwrap_or(0))
}

fn digits(s: &str) -> Option<u64> {
    (!s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())).then(|| s.parse().ok()).flatten()
}

fn seconds(h: u64, m: u64, s: u64) -> Option<Duration> {
    let total = h.checked_mul(3600)?.checked_add(m.checked_mul(60)?)?.checked_add(s)?;
    let d = Duration::from_secs(total);
    (!d.is_zero() && d <= MAX_DURATION).then_some(d)
}

/// What a command line asks for. A second launch hands it to the running app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    /// `None` means "as chosen in the app".
    Start {
        when: When,
        action: Option<Action>,
        force: Option<bool>,
    },
    Add(Duration),
    Cancel,
    Show,
    /// Start without a window (autostart).
    Tray,
}

pub const USAGE: &str = "\
shutdown-timer                       open the window
shutdown-timer 1h30                  start a timer (90, 45s, 90m, 2h, 1h30, 1:30)
shutdown-timer --at 23:30            start a timer for a time of day
shutdown-timer --add 15              postpone the running timer
shutdown-timer --cancel              cancel the running timer
shutdown-timer --tray                start hidden in the tray

Options for a timer:
--shutdown  --restart  --sleep  --hibernate  --sign-out
--force  --no-force";

/// Parses the arguments after the program name.
pub fn parse_args<S: AsRef<str>>(args: &[S]) -> Result<Command, String> {
    let (mut command, mut action, mut force) = (None, None, None);
    let mut args = args.iter().map(AsRef::as_ref);
    while let Some(arg) = args.next() {
        let new = match arg {
            "--shutdown" | "--restart" | "--sleep" | "--hibernate" | "--sign-out" => {
                let value = match arg {
                    "--shutdown" => Action::Shutdown,
                    "--restart" => Action::Restart,
                    "--sleep" => Action::Sleep,
                    "--hibernate" => Action::Hibernate,
                    _ => Action::SignOut,
                };
                if action.replace(value).is_some() {
                    return Err("more than one action".into());
                }
                continue;
            }
            "--force" | "--no-force" => {
                if force.replace(arg == "--force").is_some() {
                    return Err("--force given twice".into());
                }
                continue;
            }
            "--at" => {
                let text = args.next().ok_or("--at needs a time, e.g. --at 23:30")?;
                let time = NaiveTime::parse_from_str(text, "%H:%M").map_err(|_| format!("not a time: {text}"))?;
                Command::Start { when: When::At(time), action: None, force: None }
            }
            "--add" => {
                let text = args.next().ok_or("--add needs a duration, e.g. --add 15")?;
                Command::Add(parse_duration(text).ok_or_else(|| format!("not a duration: {text}"))?)
            }
            "--cancel" => Command::Cancel,
            "--tray" => Command::Tray,
            text => {
                let d = parse_duration(text).ok_or_else(|| format!("unknown argument: {text}"))?;
                Command::Start { when: When::In(d), action: None, force: None }
            }
        };
        if command.replace(new).is_some() {
            return Err("more than one command".into());
        }
    }
    match command {
        Some(Command::Start { when, .. }) => Ok(Command::Start { when, action, force }),
        _ if action.is_some() || force.is_some() => Err("an action needs a time, e.g. 1h30 --restart".into()),
        other => Ok(other.unwrap_or(Command::Show)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    const fn secs(s: u64) -> Duration {
        Duration::from_secs(s)
    }

    #[test]
    fn durations() {
        for (text, want) in [
            ("90", 5400),
            ("45s", 45),
            ("90m", 5400),
            ("2h", 7200),
            ("1h30", 5400),
            ("1H30M", 5400),
            ("1:30", 5400),
            ("0:05", 300),
            (" 5 ", 300),
            ("1h2m3s", 3723),
            ("99h59", 359_940),
        ] {
            assert_eq!(parse_duration(text), Some(secs(want)), "{text}");
        }
        for text in [
            "",
            "0",
            "0m",
            "-5",
            "+5",
            "abc",
            "1x",
            "h",
            "1:60",
            "1:",
            ":5",
            "30 1h",
            "5m1h",
            "1h1h",
            "5s3",
            "100h",
            "99999999999999999999",
            "18446744073709551615h",
            "5ü",
        ] {
            assert_eq!(parse_duration(text), None, "{text}");
        }
    }

    #[test]
    fn args() {
        let start = |when, action, force| Ok(Command::Start { when, action, force });
        assert_eq!(parse_args::<&str>(&[]), Ok(Command::Show));
        assert_eq!(
            parse_args(&["1h30", "--restart", "--force"]),
            start(When::In(secs(5400)), Some(Action::Restart), Some(true))
        );
        assert_eq!(
            parse_args(&["--sleep", "--at", "23:30"]),
            start(When::At(NaiveTime::from_hms_opt(23, 30, 0).unwrap()), Some(Action::Sleep), None)
        );
        assert_eq!(parse_args(&["--add", "15"]), Ok(Command::Add(secs(900))));
        assert_eq!(parse_args(&["--cancel"]), Ok(Command::Cancel));
        assert_eq!(parse_args(&["--tray"]), Ok(Command::Tray));
        for bad in [
            &["--restart"][..],
            &["5", "10"],
            &["--cancel", "--force"],
            &["--at"],
            &["--at", "25:00"],
            &["5", "--sleep", "--restart"],
            &["--nope"],
            &["0"],
        ] {
            assert!(parse_args(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn clock_time_rolls_over_to_tomorrow() {
        let now = Local.with_ymd_and_hms(2026, 6, 10, 22, 0, 0).unwrap();
        let in_hours = |h: u64| Some(SystemTime::from(now) + secs(h * 3600));
        let at = |h| When::At(NaiveTime::from_hms_opt(h, 0, 0).unwrap()).deadline(now);
        assert_eq!(at(23), in_hours(1));
        assert_eq!(at(21), in_hours(23));
        assert_eq!(at(22), in_hours(24));
    }

    #[test]
    fn warns_once_then_fires_once() {
        let e = Engine::default();
        assert!(e.start(When::In(secs(120)), Action::Restart, true));
        let t = e.timer().unwrap();
        assert_eq!(e.tick(t.deadline - secs(61)), None);
        assert_eq!(e.tick(t.deadline - secs(60)), Some(Event::Warn));
        assert_eq!(e.tick(t.deadline - secs(30)), None);
        assert!(matches!(e.tick(t.deadline), Some(Event::Fire(t)) if t.action == Action::Restart && t.force));
        assert_eq!(e.tick(t.deadline), None);
    }

    #[test]
    fn sleeping_through_the_deadline_does_nothing() {
        let e = Engine::default();
        e.start(When::In(secs(120)), Action::Shutdown, false);
        let deadline = e.timer().unwrap().deadline;
        assert_eq!(e.tick(deadline + secs(3600)), Some(Event::Missed));
        assert_eq!(e.timer(), None);
    }

    #[test]
    fn setting_the_clock_moves_only_countdowns() {
        let e = Engine::default();
        e.start(When::In(secs(600)), Action::Shutdown, false);
        let t = e.timer().unwrap();
        e.follow_clock(t.started, t.started + secs(3600));
        assert_eq!(e.timer().unwrap().deadline, t.deadline + secs(3600));
        e.follow_clock(t.started, t.started - secs(7200));
        assert_eq!(e.timer().unwrap().deadline, t.deadline - secs(3600));
        e.follow_clock(t.started, t.started + secs(2));
        assert_eq!(e.timer().unwrap().deadline, t.deadline - secs(3600));

        e.start(When::At(NaiveTime::MIN), Action::Shutdown, false);
        let t = e.timer().unwrap();
        e.follow_clock(t.started, t.started + secs(3600));
        assert_eq!(e.timer(), Some(t));
    }

    #[test]
    fn add_postpones_and_rearms_the_warning() {
        let e = Engine::default();
        assert!(!e.add(secs(60)));
        e.start(When::In(secs(30)), Action::Shutdown, false);
        let before = e.timer().unwrap().deadline;
        assert_eq!(e.tick(before - secs(20)), None, "short timers start inside the warning");
        assert!(e.add(secs(600)));
        let t = e.timer().unwrap();
        assert_eq!(t.deadline, before + secs(600));
        assert_eq!(e.tick(t.deadline - secs(59)), Some(Event::Warn));
        assert!(!e.add(MAX_DURATION));
        assert!(e.cancel() && !e.cancel());
    }

    #[test]
    fn remaining_text() {
        assert_eq!(format_remaining(secs(300)), "05:00");
        assert_eq!(format_remaining(Duration::from_millis(299_100)), "05:00");
        assert_eq!(format_remaining(secs(3909)), "1:05:09");
        assert_eq!(format_remaining(Duration::ZERO), "00:00");
    }
}
