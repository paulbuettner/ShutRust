<p align="center"><img src="assets/banner.png" alt="ShutRust: the shutdown timer for Windows. One small exe, written in Rust."></p>

<p align="center">
  <a href="../../actions/workflows/build.yml"><img src="../../actions/workflows/build.yml/badge.svg?branch=main" alt="Build status"></a>
  <img src="https://img.shields.io/badge/platform-Windows%2010%20%2F%2011-1b86a8" alt="Windows 10 and 11">
  <img src="https://img.shields.io/badge/built%20with-Rust-de783c" alt="Built with Rust">
  <img src="https://img.shields.io/badge/languages-Deutsch%20%2F%20English-2f7d32" alt="German and English">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-555" alt="MIT license"></a>
</p>

<p align="center">
  <a href="#features">Features</a> · <a href="#install">Install</a> · <a href="#command-line">Command line</a> · <a href="#kurz-auf-deutsch">Kurz auf Deutsch</a> · <a href="#for-developers">For developers</a>
</p>

ShutRust turns your PC off when you want it to: after a while or at a time of day. Portable or installed, no runtime, no account.

> [!NOTE]
> **Version 1.0.1, in testing.** The automated tests pass on Windows. Shutting down, sleep and the tray icon still need a test on a real PC.

## Features

| Timer | Actions |
|---|---|
| Start with one click on a preset, set your own duration or pick a time of day. Postpone or cancel at any time. | Shut down, restart, sleep, hibernate or sign out. |
| **No lost work** | **Always in view** |
| Windows still asks about unsaved work, unless you choose to force apps to close. One minute before the end the window comes up. | Live countdown with a chart, or hidden in the tray. Dark and light theme, always on top, start with Windows. |

<table>
<tr>
<td><img src="assets/timer.png" alt="Choosing a duration and an action, dark theme"></td>
<td><img src="assets/light.png" alt="The same view in German with the light theme"></td>
</tr>
</table>

**Good to know**

- The app itself keeps the time. Quitting it from the tray cancels the timer, closing the window does not.
- If the PC was asleep when the time ran out, nothing happens on wake-up.

## Install

Every [release](../../releases) has two files. Both are for 64-bit Windows 10 and 11 and contain the same app:

| File | For |
|---|---|
| `shutrust-<version>-winx64-setup.msi` | **Installing.** Adds ShutRust to the start menu and to the installed apps. Needs no administrator rights, as it installs only for you. |
| `shutrust-<version>-winx64-portable.exe` | **Portable.** Put it in a folder of your choice and start it, nothing gets installed. |

**Security warning on the first start:** The files are not signed yet, so Windows may show "Windows protected your PC". Choose "More info", then "Run anyway". With the installer this can only come up for the downloaded msi, not for the installed app.

**Updating:** Run the newer msi, or replace the portable exe. The msi closes a running ShutRust, which cancels its timer. If "Start with Windows" is on and the portable exe has a new name or place, turn it on again.

**Uninstalling:** Use the Windows settings. Your ShutRust settings stay in `%APPDATA%\ShutRust`.

**Updating from the old shutdown timer:** Quit the old app, then turn on "Start with Windows" in the settings. That replaces the old autostart entry.

## Command line

Good for shortcuts and macro keys. If ShutRust is already running, the command goes to the running one.
The installed exe is `%LOCALAPPDATA%\Programs\ShutRust\shutrust.exe`. For the portable one, use its file name instead of `shutrust.exe`.

| Command | Effect |
|---|---|
| `shutrust.exe` | open the window |
| `shutrust.exe 1h30` | start a timer (`90`, `45s`, `90m`, `2h`, `1h30`, `1:30`; a plain number is minutes) |
| `shutrust.exe --at 23:30` | start a timer for a time of day |
| `shutrust.exe --add 15` | postpone the running timer |
| `shutrust.exe --cancel` | cancel the running timer |
| `shutrust.exe --tray` | start hidden in the tray |

A timer takes `--shutdown`, `--restart`, `--sleep`, `--hibernate` or `--sign-out`, and `--force` or `--no-force`.
Without them, the choice last made in the app is used. Example: `shutrust.exe 2h --restart --force`

## Kurz auf Deutsch

**ShutRust** ist ein kleiner Shutdown-Timer für Windows 10 und 11. Er fährt den PC nach einer Dauer oder zu einer Uhrzeit herunter, startet ihn neu, versetzt ihn in den Energiespar- oder Ruhezustand oder meldet dich ab. Ein laufender Timer lässt sich verschieben oder abbrechen, und eine Minute vorher kommt das Fenster nach vorn. Die Oberfläche gibt es auf Deutsch und Englisch, umstellen kannst du sie in den Einstellungen.

Zum Installieren nimmst du die Datei `…-setup.msi`, ohne Installation läuft `…-portable.exe`. Meldet Windows beim ersten Start „Der Computer wurde durch Windows geschützt“, klick auf „Weitere Informationen“ und dann auf „Trotzdem ausführen“. Das liegt an der fehlenden Signatur.

## For developers

Install [Rust](https://rustup.rs), then:

```bash
cargo test
cargo build --release
```

The exe is `target\release\shutrust.exe`. Debug builds only print what they would do instead of powering off. Development happens on the branch `dev`.

Every build on GitHub makes the portable exe and the msi. For a release, raise the version in `Cargo.toml` and push a matching tag such as `v1.0.1`: that makes a draft release with both files.

| Path | Content |
|---|---|
| `src/timer.rs` | Timer logic and command line, free of Windows calls |
| `src/app.rs` | The window |
| `src/tray.rs`, `src/win.rs` | Tray icon and everything that talks to Windows |
| `src/settings.rs` | Settings, stored in `%APPDATA%\ShutRust\settings.json` |
| `installer/` | The msi and its test |
| `assets/` | Logo and pictures |

## License

MIT, see [LICENSE](LICENSE). Not affiliated with the Rust Foundation or Microsoft.
