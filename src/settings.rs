//! User settings, stored as JSON in %APPDATA%\PsShutdownTimer.

use std::{env, fs, io, path::PathBuf};

use serde::{Deserialize, Serialize};

use crate::{timer::Action, win};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Lang {
    De,
    En,
}

impl Lang {
    pub fn pick(self, de: &'static str, en: &'static str) -> &'static str {
        match self {
            Self::De => de,
            Self::En => en,
        }
    }

    pub fn action(self, action: Action) -> &'static str {
        match action {
            Action::Shutdown => self.pick("Herunterfahren", "Shut down"),
            Action::Restart => self.pick("Neu starten", "Restart"),
            Action::Sleep => self.pick("Energie sparen", "Sleep"),
            Action::Hibernate => self.pick("Ruhezustand", "Hibernate"),
            Action::SignOut => self.pick("Abmelden", "Sign out"),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Theme {
    #[default]
    System,
    Dark,
    Light,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub lang: Lang,
    pub theme: Theme,
    pub always_on_top: bool,
    /// Hide to the tray when a timer is started in the window.
    pub hide_on_start: bool,
    pub action: Action,
    pub force: bool,
    /// Last duration set in the window.
    pub minutes: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            lang: if win::system_is_german() { Lang::De } else { Lang::En },
            theme: Theme::System,
            always_on_top: false,
            hide_on_start: true,
            action: Action::Shutdown,
            force: false,
            minutes: 60,
        }
    }
}

fn path() -> Option<PathBuf> {
    Some(PathBuf::from(env::var_os("APPDATA")?).join("PsShutdownTimer").join("settings.json"))
}

impl Settings {
    /// A missing or broken file gives the defaults.
    pub fn load() -> Self {
        path().and_then(|p| fs::read(p).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn save(&self) -> io::Result<()> {
        let path = path().ok_or(io::ErrorKind::NotFound)?;
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(path, serde_json::to_vec_pretty(self)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_fields_use_defaults() {
        let s: Settings = serde_json::from_str(r#"{"lang":"En","action":"Restart"}"#).unwrap();
        assert_eq!(s, Settings { lang: Lang::En, action: Action::Restart, ..Default::default() });
    }
}
