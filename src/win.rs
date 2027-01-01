//! Everything that talks to Windows directly.

use std::{
    env,
    ffi::{OsStr, OsString},
    fs::{File, OpenOptions},
    io::{self, Read, Write},
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::CommandExt,
    },
    path::PathBuf,
    process::{self, Stdio},
    ptr::{null, null_mut},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

use windows_sys::{
    Win32::{
        Foundation::{
            ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND, ERROR_PIPE_BUSY, ERROR_SUCCESS, HWND, INVALID_HANDLE_VALUE,
            WIN32_ERROR,
        },
        Globalization::GetUserDefaultUILanguage,
        Graphics::Dwm::{DWMWA_CLOAK, DwmSetWindowAttribute},
        Security::{
            AdjustTokenPrivileges, LookupPrivilegeValueW, SE_PRIVILEGE_ENABLED, SE_SHUTDOWN_NAME,
            TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES,
        },
        Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_INBOUND, SECURITY_IDENTIFICATION},
        System::{
            Pipes::{ConnectNamedPipe, CreateNamedPipeW, PIPE_REJECT_REMOTE_CLIENTS, PIPE_UNLIMITED_INSTANCES},
            Power::{GetPwrCapabilities, SYSTEM_POWER_CAPABILITIES, SetSuspendState},
            Registry::{HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW},
            SystemInformation::GetSystemDirectoryW,
            SystemServices::LANG_GERMAN,
            Threading::{CREATE_NO_WINDOW, GetCurrentProcess, OpenProcessToken},
            WindowsProgramming::GetUserNameW,
        },
        UI::WindowsAndMessaging::{
            ASFW_ANY, AllowSetForegroundWindow, GWL_EXSTYLE, GetWindowLongW, HWND_BROADCAST, HWND_NOTOPMOST,
            HWND_TOPMOST, IsIconic, MB_ICONERROR, MB_SETFOREGROUND, MessageBoxW, SC_MONITORPOWER, SW_HIDE, SW_RESTORE,
            SW_SHOW, SW_SHOWNA, SW_SHOWNOACTIVATE, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
            SendNotifyMessageW, SetForegroundWindow, SetWindowPos, ShowWindowAsync, WM_SYSCOMMAND, WS_EX_TOPMOST,
        },
    },
    core::{PCWSTR, w},
};

use crate::timer::Action;

const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const RUN_VALUE: &str = "ShutRust";
/// The entry of versions before the app was renamed.
const OLD_RUN_VALUE: &str = "PsShutdownTimer";

/// More than any valid command line needs.
const MAX_MESSAGE: u64 = 4096;

fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain([0]).collect()
}

fn check(code: WIN32_ERROR) -> io::Result<()> {
    if code == ERROR_SUCCESS { Ok(()) } else { Err(io::Error::from_raw_os_error(code as i32)) }
}

/// Carries out the action right now. Debug builds only print it.
pub fn execute(action: Action, force: bool) -> Result<(), String> {
    let args = shutdown_args(action, force);
    if cfg!(debug_assertions) {
        eprintln!("debug build, would do: {action:?} {args:?}");
        return Ok(());
    }
    match args {
        Some(args) => run_shutdown(&args),
        None => sleep(),
    }
    .map_err(|e| e.to_string())
}

/// Arguments for shutdown.exe, `None` for sleep, which it cannot do.
fn shutdown_args(action: Action, force: bool) -> Option<Vec<&'static str>> {
    // `/t 0` because any longer timeout implies `/f`.
    let mut args = match action {
        Action::Shutdown => vec!["/s", "/t", "0"],
        Action::Restart => vec!["/r", "/t", "0"],
        Action::SignOut => vec!["/l"],
        Action::Hibernate => vec!["/h"],
        Action::Sleep => return None,
    };
    if force && action.can_force() {
        args.push("/f");
    }
    Some(args)
}

fn run_shutdown(args: &[&str]) -> io::Result<()> {
    // Full path, so a shutdown.exe next to the app or in PATH is never run.
    let mut buf = [0; 260];
    let len = unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if len == 0 || len > buf.len() {
        return Err(io::Error::last_os_error());
    }
    let exe = PathBuf::from(OsString::from_wide(&buf[..len])).join("shutdown.exe");
    let status = process::Command::new(exe)
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    // Its exit code is a Windows error code; its output is in the OEM code page.
    check(status.code().unwrap_or(1) as u32)
}

fn sleep() -> io::Result<()> {
    let mut power = SYSTEM_POWER_CAPABILITIES::default();
    if unsafe { GetPwrCapabilities(&mut power) } != 0 && power.AoAc != 0 {
        // Modern Standby has no call of its own: it begins when the display is turned off.
        const OFF: isize = 2;
        let sent = unsafe { SendNotifyMessageW(HWND_BROADCAST, WM_SYSCOMMAND, SC_MONITORPOWER as usize, OFF) };
        return if sent == 0 { Err(io::Error::last_os_error()) } else { Ok(()) };
    }
    enable_shutdown_privilege()?;
    if unsafe { SetSuspendState(0, 0, 0) } == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

/// SetSuspendState needs the privilege, which is present but off by default.
fn enable_shutdown_privilege() -> io::Result<()> {
    unsafe {
        let mut token = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES, &mut token) == 0 {
            return Err(io::Error::last_os_error());
        }
        let token = OwnedHandle::from_raw_handle(token);
        let mut privileges = TOKEN_PRIVILEGES { PrivilegeCount: 1, ..Default::default() };
        privileges.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
        if LookupPrivilegeValueW(null(), SE_SHUTDOWN_NAME, &mut privileges.Privileges[0].Luid) == 0
            || AdjustTokenPrivileges(token.as_raw_handle(), 0, &privileges, 0, null_mut(), null_mut()) == 0
        {
            return Err(io::Error::last_os_error());
        }
        // Succeeds even if it could not enable the privilege; the last error tells.
        check(windows_sys::Win32::Foundation::GetLastError())
    }
}

pub fn autostart_enabled() -> bool {
    run_command().is_ok_and(|command| run_entry_is(RUN_VALUE, &command))
}

pub fn set_autostart(on: bool) -> io::Result<()> {
    delete_run_entry(OLD_RUN_VALUE)?;
    if on { set_run_entry(RUN_VALUE, &run_command()?) } else { delete_run_entry(RUN_VALUE) }
}

fn run_command() -> io::Result<OsString> {
    let mut command = OsString::from("\"");
    command.push(env::current_exe()?);
    command.push("\" --tray");
    Ok(command)
}

fn run_entry_is(name: &str, command: &OsStr) -> bool {
    let want = wide(command);
    // One spare character, which Windows may ask for; longer data is not ours anyway.
    let mut data = vec![0u16; want.len() + 1];
    let mut bytes = size_of_val(&data[..]) as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            RUN_KEY,
            wide(name).as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            data.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    status == ERROR_SUCCESS && data.starts_with(&want)
}

fn set_run_entry(name: &str, command: &OsStr) -> io::Result<()> {
    let data = wide(command);
    check(unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            RUN_KEY,
            wide(name).as_ptr(),
            REG_SZ,
            data.as_ptr().cast(),
            size_of_val(&data[..]) as u32,
        )
    })
}

fn delete_run_entry(name: &str) -> io::Result<()> {
    match unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, wide(name).as_ptr()) } {
        ERROR_FILE_NOT_FOUND => Ok(()),
        code => check(code),
    }
}

pub fn system_is_german() -> bool {
    // The low 10 bits are the language, the rest is the country.
    u32::from(unsafe { GetUserDefaultUILanguage() }) & 0x3ff == LANG_GERMAN
}

/// Blocking error dialog.
pub fn error_box(text: &str) {
    let flags = MB_ICONERROR | MB_SETFOREGROUND;
    unsafe { MessageBoxW(null_mut(), wide(text).as_ptr(), w!("ShutRust"), flags) };
}

/// The app window, usable from any thread, also while it is hidden.
/// Everything is asynchronous, so a busy UI thread cannot block the deadline.
#[derive(Clone, Copy)]
pub struct Window(pub isize);

impl Window {
    fn hwnd(self) -> HWND {
        self.0 as HWND
    }

    fn minimized(self) -> bool {
        unsafe { IsIconic(self.hwnd()) != 0 }
    }

    /// Shows, restores and focuses.
    pub fn show(self) {
        let how = if self.minimized() { SW_RESTORE } else { SW_SHOW };
        unsafe { ShowWindowAsync(self.hwnd(), how) };
        // Windows may refuse the focus; then the window is at least visible.
        self.raise();
        unsafe { SetForegroundWindow(self.hwnd()) };
    }

    /// Shows on top of everything without taking the keyboard focus.
    pub fn show_warning(self) {
        let how = if self.minimized() { SW_SHOWNOACTIVATE } else { SW_SHOWNA };
        unsafe { ShowWindowAsync(self.hwnd(), how) };
        self.raise();
    }

    pub fn hide(self) {
        unsafe { ShowWindowAsync(self.hwnd(), SW_HIDE) };
    }

    /// Keeps a shown window off the screen and the task bar. Cosmetic, so a failure is ignored.
    pub fn cloak(self, on: bool) {
        let on = i32::from(on);
        unsafe { DwmSetWindowAttribute(self.hwnd(), DWMWA_CLOAK as u32, (&raw const on).cast(), 4) };
    }

    /// Briefly topmost, as a background app may not pass the active window otherwise.
    fn raise(self) {
        // shortcut: two calls within milliseconds can leave it topmost, read the setting instead if that is ever seen
        let topmost = unsafe { GetWindowLongW(self.hwnd(), GWL_EXSTYLE) } as u32 & WS_EX_TOPMOST != 0;
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS;
        unsafe {
            SetWindowPos(self.hwnd(), HWND_TOPMOST, 0, 0, 0, 0, flags);
            if !topmost {
                SetWindowPos(self.hwnd(), HWND_NOTOPMOST, 0, 0, 0, 0, flags);
            }
        }
    }
}

pub enum Instance {
    /// This is the only instance; serve the pipe.
    First(PipeServer),
    /// Another instance took the arguments.
    Forwarded,
}

pub struct PipeServer {
    name: OsString,
    /// The instance waiting for the next client.
    pipe: File,
}

/// Becomes the single instance of this user, or sends `args` to it.
pub fn claim_instance(args: &[String]) -> io::Result<Instance> {
    let mut buf = [0; 257];
    let mut len = buf.len() as u32;
    if unsafe { GetUserNameW(buf.as_mut_ptr(), &mut len) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let mut name = OsString::from(r"\\.\pipe\ShutRust-");
    // `len` includes the terminator.
    name.push(OsString::from_wide(&buf[..len as usize - 1]));
    claim_pipe(name, args)
}

fn claim_pipe(name: OsString, args: &[String]) -> io::Result<Instance> {
    let give_up = Instant::now() + Duration::from_secs(2);
    loop {
        // Busy: between two clients. Denied: another launch created the pipe just now.
        let error = match send(&name, args) {
            Ok(()) => return Ok(Instance::Forwarded),
            Err(e) if is(&e, ERROR_FILE_NOT_FOUND) => match create_pipe(&name, FILE_FLAG_FIRST_PIPE_INSTANCE) {
                Ok(pipe) => return Ok(Instance::First(PipeServer { name, pipe })),
                Err(e) if is(&e, ERROR_ACCESS_DENIED) => e,
                Err(e) => return Err(e),
            },
            Err(e) if is(&e, ERROR_PIPE_BUSY) => e,
            Err(e) => return Err(e),
        };
        if Instant::now() > give_up {
            return Err(error);
        }
        thread::sleep(Duration::from_millis(20));
    }
}

fn is(e: &io::Error, code: WIN32_ERROR) -> bool {
    e.raw_os_error() == Some(code as i32)
}

fn create_pipe(name: &OsStr, flags: u32) -> io::Result<File> {
    let handle = unsafe {
        CreateNamedPipeW(
            wide(name).as_ptr(),
            PIPE_ACCESS_INBOUND | flags,
            PIPE_REJECT_REMOTE_CLIENTS,
            PIPE_UNLIMITED_INSTANCES,
            0,
            MAX_MESSAGE as u32,
            0,
            null(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe { File::from_raw_handle(handle) })
}

/// Sends the arguments, one per line. The last newline proves that all arrived.
fn send(name: &OsStr, args: &[String]) -> io::Result<()> {
    // Without the flag, a fake server could act in the name of this user.
    let mut pipe = OpenOptions::new().write(true).security_qos_flags(SECURITY_IDENTIFICATION).open(name)?;
    // Lets the running instance come to the front; being refused is harmless.
    unsafe { AllowSetForegroundWindow(ASFW_ANY) };
    pipe.write_all((args.join("\n") + "\n").as_bytes())
}

/// `None` if the client sent nothing, not all, too much or not UTF-8.
fn receive(pipe: File) -> Option<Vec<String>> {
    let mut text = String::new();
    let len = pipe.take(MAX_MESSAGE).read_to_string(&mut text).ok()?;
    if len as u64 == MAX_MESSAGE {
        return None;
    }
    let text = text.strip_suffix('\n')?;
    Some(if text.is_empty() { vec![] } else { text.split('\n').map(String::from).collect() })
}

impl PipeServer {
    /// Spawns a thread that calls `on_args` for each later launch.
    pub fn serve(self, on_args: impl Fn(Vec<String>) + Send + 'static) {
        let on_args = Arc::new(Mutex::new(on_args));
        let Self { name, mut pipe } = self;
        thread::spawn(move || {
            loop {
                // Also fails if a client is already there or gone again; its data can be read all the same.
                unsafe { ConnectNamedPipe(pipe.as_raw_handle(), null_mut()) };
                let next = loop {
                    match create_pipe(&name, 0) {
                        Ok(next) => break next,
                        Err(_) => thread::sleep(Duration::from_millis(100)),
                    }
                };
                let client = std::mem::replace(&mut pipe, next);
                let on_args = on_args.clone();
                // Own thread, so a client that never sends or closes blocks nobody.
                thread::spawn(move || {
                    if let Some(args) = receive(client) {
                        on_args.lock().unwrap_or_else(|e| e.into_inner())(args);
                    }
                });
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;

    #[test]
    fn shutdown_arguments() {
        assert_eq!(shutdown_args(Action::Shutdown, false).unwrap(), ["/s", "/t", "0"]);
        assert_eq!(shutdown_args(Action::Restart, true).unwrap(), ["/r", "/t", "0", "/f"]);
        assert_eq!(shutdown_args(Action::SignOut, true).unwrap(), ["/l", "/f"]);
        assert_eq!(shutdown_args(Action::Hibernate, true).unwrap(), ["/h"]);
        assert_eq!(shutdown_args(Action::Sleep, true), None);
    }

    #[test]
    fn autostart_entry() {
        let name = "ShutRust-test";
        let ours = run_command().unwrap();
        delete_run_entry(name).unwrap();
        assert!(!run_entry_is(name, &ours));
        set_run_entry(name, &ours).unwrap();
        assert!(run_entry_is(name, &ours));
        for other in ["\"C:\\old\\timer.exe\"".into(), { ours.clone().into_string().unwrap() + "x" }] {
            set_run_entry(name, other.as_ref()).unwrap();
            assert!(!run_entry_is(name, &ours), "{other}");
        }
        delete_run_entry(name).unwrap();
        delete_run_entry(name).unwrap();
        assert!(!run_entry_is(name, &ours));
    }

    #[test]
    fn pipe_round_trip() {
        let name = OsString::from(format!(r"\\.\pipe\ShutRust-test-{}", process::id()));
        let Instance::First(server) = claim_pipe(name.clone(), &[]).unwrap() else { panic!("pipe taken") };
        let forward = |args: &[&str]| {
            let args: Vec<_> = args.iter().map(ToString::to_string).collect();
            assert!(matches!(claim_pipe(name.clone(), &args).unwrap(), Instance::Forwarded));
        };
        let raw = || {
            loop {
                match OpenOptions::new().write(true).open(&name) {
                    Err(e) if is(&e, ERROR_PIPE_BUSY) => thread::sleep(Duration::from_millis(5)),
                    other => break other.unwrap(),
                }
            }
        };

        // Gone again before the server even listens.
        forward(&["1h30", "--restart"]);
        let (tx, rx) = mpsc::channel();
        server.serve(move |args| tx.send(args).unwrap());
        let next = || rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(next(), ["1h30", "--restart"]);

        let _silent = raw();
        drop(raw());
        raw().write_all(b"\xff\xfe\n").unwrap();
        raw().write_all(b"--canc").unwrap();
        // May fail once the server has read enough.
        let _ = raw().write_all(&[b'\n'; 10_000]);

        forward(&["--add", "15"]);
        assert_eq!(next(), ["--add", "15"]);
        forward(&[]);
        assert!(next().is_empty());
    }
}
