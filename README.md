# Simple Shutdown Timer

A small shutdown timer for Windows 10 and 11: one exe, no installer, no runtime. Written in Rust.

I use it with a cheap AliExpress Stream Deck, so everything also works from the command line.

![Window](docs/window.png)

## Features

- Shut down, restart, sleep, hibernate or sign out
- After a duration (presets or your own) or at a time of day
- Live countdown in the window and when pointing at the tray icon
- Postpone or cancel a running timer, with a warning one minute before the end
- Optional: force apps to close. Off by default, so Windows still asks about unsaved work
- German and English, dark and light theme, always on top, start with Windows

Good to know:

- The app itself keeps the time. Quitting it from the tray cancels the timer; closing the window does not.
- If the PC was asleep when the time ran out, nothing happens on wake-up.

## Command line / Stream Deck

If the app is already running, the command goes to the running one.

| Command | Effect |
|---|---|
| `shutdown-timer.exe` | open the window |
| `shutdown-timer.exe 1h30` | start a timer (`90`, `45s`, `90m`, `2h`, `1h30`, `1:30`; a plain number is minutes) |
| `shutdown-timer.exe --at 23:30` | start a timer for a time of day |
| `shutdown-timer.exe --add 15` | postpone the running timer |
| `shutdown-timer.exe --cancel` | cancel the running timer |
| `shutdown-timer.exe --tray` | start hidden in the tray |

A timer takes `--shutdown`, `--restart`, `--sleep`, `--hibernate` or `--sign-out`, and `--force` or `--no-force`.
Without them, the choice last made in the app is used. Example: `shutdown-timer.exe 2h --restart --force`

## Updating from 0.x

Quit the old app, then turn on "Start with Windows" again in the settings. That replaces the old autostart entry.

## Build

Install [Rust](https://rustup.rs), then:

```
cargo test
cargo build --release
```

The exe is `target\release\shutdown-timer.exe`. Debug builds only print what they would do instead of powering off.

Settings are stored in `%APPDATA%\PsShutdownTimer\settings.json`.
