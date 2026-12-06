// SPDX-License-Identifier: GPL-3.0-or-later
//! Process and window facts: whether a pid lives, one running copy at a
//! time, the taskbar identity, the Store package identity, an error box and
//! the Authenticode check, plus the `macronaut-shell` traits over them.

use std::path::Path;
use std::time::{Duration, Instant};

use macronaut_shell::platform::{
    Notifier, PackageIdentity, ProcessProbe, SignatureCheck, SignatureStatus,
};
use windows::Win32::Foundation::{
    APPMODEL_ERROR_NO_PACKAGE, CloseHandle, ERROR_ALREADY_EXISTS, ERROR_INSUFFICIENT_BUFFER,
    GetLastError, HANDLE, HWND, LPARAM, POINT, RECT, WAIT_OBJECT_0,
};
use windows::Win32::Security::WinTrust::{
    WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA, WINTRUST_DATA_0, WINTRUST_FILE_INFO,
    WTD_CHOICE_FILE, WTD_REVOKE_NONE, WTD_SAFER_FLAG, WTD_STATEACTION_CLOSE,
    WTD_STATEACTION_VERIFY, WTD_UI_NONE, WinVerifyTrust,
};
use windows::Win32::Storage::Packaging::Appx::GetCurrentPackageFullName;
use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, EVENT_MODIFY_STATE, GetCurrentProcessId, GetExitCodeProcess,
    INFINITE, OpenEventW, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_SYNCHRONIZE, QueryFullProcessImageNameW, SetEvent, WaitForSingleObject,
};
use windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GA_ROOT, GetAncestor, GetClassNameW, GetForegroundWindow, GetWindowRect,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, IsZoomed, MB_ICONERROR, MB_OK,
    MB_SETFOREGROUND, MB_TOPMOST, MessageBoxW, SW_RESTORE, SetForegroundWindow, ShowWindow,
    WindowFromPoint,
};
use windows::core::{BOOL, HSTRING, PWSTR};

/// The app's taskbar identity and the base of its mutex name.
pub const APP_USER_MODEL_ID: &str = "Macronaut.App.1";
/// The single-instance mutex.
pub const INSTANCE_MUTEX: &str = "Local\\Macronaut.App.1";
/// The event a second launch sets to ask the first copy to show itself; the
/// first copy may sit in the tray, where no window can be found.
pub const SHOW_EVENT: &str = "Local\\Macronaut.App.1.Show";

/// `STILL_ACTIVE`: the exit code of a process that has not exited.
const STILL_ACTIVE: u32 = 259;

/// A kernel handle, closed on drop.
struct Owned(HANDLE);
impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: the handle was opened by this module and is closed once.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

fn open_process(pid: u32) -> Option<Owned> {
    // SAFETY: OpenProcess only reads its arguments; failure is an Err.
    unsafe {
        OpenProcess(
            PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION,
            false,
            pid,
        )
    }
    .ok()
    .map(Owned)
}

/// Whether `pid` is a running process. One that cannot be opened counts as
/// gone; one whose exit code cannot be read counts as alive, since waiting
/// a little longer is safer than replacing a running exe.
pub fn is_alive(pid: u32) -> bool {
    let Some(h) = open_process(pid) else {
        return false;
    };
    let mut code = 0u32;
    // SAFETY: the handle is open with query rights and `code` is writable.
    match unsafe { GetExitCodeProcess(h.0, &mut code) } {
        Ok(()) => code == STILL_ACTIVE,
        Err(_) => true,
    }
}

/// Wait up to `timeout` for `pid` to exit; true when it has (or never
/// existed).
pub fn wait_for_exit(pid: u32, timeout: Duration) -> bool {
    let Some(h) = open_process(pid) else {
        return true;
    };
    let deadline = Instant::now() + timeout;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        let ms = u32::try_from(left.as_millis()).unwrap_or(u32::MAX);
        // SAFETY: the handle is open with SYNCHRONIZE rights.
        let r = unsafe { WaitForSingleObject(h.0, ms) };
        if r == WAIT_OBJECT_0 {
            return true;
        }
        if left.is_zero() {
            return !is_alive(pid);
        }
    }
}

/// This process's id.
pub fn current_pid() -> u32 {
    // SAFETY: takes no arguments.
    unsafe { GetCurrentProcessId() }
}

/// Whether this copy of the app is the only one running.
pub enum Instance {
    /// The first copy. Keep the guard alive for as long as the app runs.
    First(InstanceGuard),
    /// Another copy already runs.
    Second,
}

/// Holds the single-instance mutex; released on drop (or process exit).
pub struct InstanceGuard {
    _mutex: Option<Owned>,
}

/// Claim the named mutex `name` ([`INSTANCE_MUTEX`] for the app). A mutex
/// that cannot be made at all counts as first: refusing to start would be
/// worse than two copies.
pub fn single_instance(name: &str) -> Instance {
    let wide = HSTRING::from(name);
    // SAFETY: `wide` is a NUL-terminated name that outlives the call; no
    // security attributes.
    let made = unsafe { CreateMutexW(None, false, &wide) };
    // SAFETY: reads this thread's last error, set by the call above.
    let existed = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    match made {
        Ok(h) if existed => {
            drop(Owned(h));
            Instance::Second
        }
        Ok(h) => Instance::First(InstanceGuard {
            _mutex: Some(Owned(h)),
        }),
        Err(e) => {
            tracing::warn!("single-instance mutex unavailable: {e}");
            Instance::First(InstanceGuard { _mutex: None })
        }
    }
}

struct Search {
    prefix: String,
    own_pid: u32,
    found: Option<HWND>,
}

unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    // SAFETY: `lparam` is the `Search` that `find_window` passed in, alive
    // and not otherwise borrowed for the whole EnumWindows call.
    let search = unsafe { &mut *(lparam.0 as *mut Search) };
    let mut pid = 0u32;
    // SAFETY: `hwnd` comes from EnumWindows; `pid` is writable.
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    // SAFETY: any window handle is accepted.
    let visible = unsafe { IsWindowVisible(hwnd) }.as_bool();
    if pid != search.own_pid
        && visible
        && crate::capture::window_title(hwnd).is_some_and(|t| t.starts_with(&search.prefix))
    {
        search.found = Some(hwnd);
        return BOOL(0);
    }
    BOOL(1)
}

/// A visible top-level window of another process whose title starts with
/// `prefix` (the first copy's main window: `Macronaut · `).
pub fn find_window(prefix: &str) -> Option<HWND> {
    let mut search = Search {
        prefix: prefix.to_string(),
        own_pid: current_pid(),
        found: None,
    };
    // SAFETY: the callback only runs during this call, while `search` lives.
    // EnumWindows reports an error when the callback stops it early, which
    // is how a find ends; the answer is in `search`.
    let _ = unsafe { EnumWindows(Some(enum_proc), LPARAM(&raw mut search as isize)) };
    search.found
}

/// Bring the first copy's window to the front (restored if minimised).
/// Call from the second copy, which may still take the foreground because
/// the user just started it. Returns whether a window was found.
pub fn bring_to_front(prefix: &str) -> bool {
    let Some(hwnd) = find_window(prefix) else {
        return false;
    };
    // SAFETY: `hwnd` is a window handle; a stale one makes these no-ops.
    if unsafe { IsIconic(hwnd) }.as_bool() {
        // SAFETY: as above.
        let _ = unsafe { ShowWindow(hwnd, SW_RESTORE) };
    }
    // SAFETY: as above.
    let _ = unsafe { SetForegroundWindow(hwnd) };
    true
}

/// Give the process its taskbar identity, so pinned shortcuts and the
/// running window group together. Call before any window exists.
pub fn set_app_user_model_id(id: &str) -> bool {
    // SAFETY: the string outlives the call.
    unsafe { SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(id)) }.is_ok()
}

/// The MSIX package full name of this process; `None` outside a package.
pub fn package_full_name() -> Option<String> {
    let mut len = 0u32;
    // SAFETY: a zero length with no buffer asks for the needed length.
    let r = unsafe { GetCurrentPackageFullName(&mut len, None) };
    if r == APPMODEL_ERROR_NO_PACKAGE || r != ERROR_INSUFFICIENT_BUFFER || len == 0 {
        return None;
    }
    let mut buf = vec![0u16; len as usize];
    // SAFETY: `buf` holds `len` wide characters, as `len` says.
    let r = unsafe { GetCurrentPackageFullName(&mut len, Some(PWSTR(buf.as_mut_ptr()))) };
    if r.is_err() {
        return None;
    }
    let end = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(buf.get(..end)?))
}

/// Show an error box and wait for it to close. For the few moments no
/// window exists to show an error in (applying an update).
pub fn error_box(title: &str, message: &str) {
    // SAFETY: both strings outlive the call; no owner window.
    unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(message),
            &HSTRING::from(title),
            MB_OK | MB_ICONERROR | MB_SETFOREGROUND | MB_TOPMOST,
        )
    };
}

/// Ask the copy that owns the event `name` ([`SHOW_EVENT`]) to show its
/// window. Returns whether a copy was there to ask.
pub fn signal_show(name: &str) -> bool {
    // SAFETY: the name outlives the call; only the right to set is asked.
    let Ok(h) = (unsafe { OpenEventW(EVENT_MODIFY_STATE, false, &HSTRING::from(name)) }) else {
        return false;
    };
    let h = Owned(h);
    // SAFETY: `h` is an open event handle with modify rights.
    unsafe { SetEvent(h.0) }.is_ok()
}

/// Own the event `name` and run `on_show` on a thread of its own each time
/// a later launch sets it. The thread lives as long as the process.
/// Returns whether the event could be made.
pub fn listen_for_show(name: &str, on_show: impl Fn() + Send + 'static) -> bool {
    // SAFETY: the name outlives the call; auto-reset, initially unset.
    let Ok(h) = (unsafe { CreateEventW(None, false, false, &HSTRING::from(name)) }) else {
        return false;
    };
    // A handle is a number the kernel hands out; it is carried to the
    // thread as one, since the pointer type is not `Send`.
    let raw = h.0 as isize;
    let spawned = std::thread::Builder::new()
        .name("show-listener".into())
        .spawn(move || {
            let h = HANDLE(raw as *mut core::ffi::c_void);
            loop {
                // SAFETY: the handle stays open for the life of the process
                // (it is never closed), so waiting on it is always valid.
                if unsafe { WaitForSingleObject(h, INFINITE) } != WAIT_OBJECT_0 {
                    return;
                }
                on_show();
            }
        });
    spawned.is_ok()
}

/// A writer to the console of the process that started this one, for the
/// command-line modes of a windowed exe (which has no console of its own).
/// `None` when started without one, from Explorer for instance.
pub fn parent_console() -> Option<std::fs::File> {
    // SAFETY: takes a plain value; failure (no parent console, or a console
    // already attached) is an Err.
    unsafe { AttachConsole(ATTACH_PARENT_PROCESS) }.ok()?;
    std::fs::OpenOptions::new().write(true).open("CONOUT$").ok()
}

/// A WinVerifyTrust result in words.
pub fn trust_reason(code: i32) -> (bool, String) {
    let text = match code as u32 {
        0x0000_0000 => return (true, "signed and trusted".into()),
        0x800B_0100 => "not signed",
        0x800B_0101 => "the signing certificate has expired",
        0x800B_0109 => "signed by an untrusted root certificate",
        0x800B_010C => "the signing certificate was revoked",
        0x800B_0111 => "the signing certificate is explicitly distrusted",
        0x8009_6010 => "the file was modified after it was signed",
        0x8009_2026 => "local security settings blocked the check",
        other => return (false, format!("verification failed (0x{other:08X})")),
    };
    (false, text.into())
}

/// The Authenticode verdict on a file's embedded signature. Never fails: a
/// check that cannot run is an untrusted verdict saying why.
pub fn signature_status(path: &Path) -> SignatureStatus {
    if !path.is_file() {
        return SignatureStatus {
            trusted: false,
            reason: "file not found".into(),
        };
    }
    let wide = HSTRING::from(path.as_os_str());
    let mut file = WINTRUST_FILE_INFO {
        cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: windows::core::PCWSTR(wide.as_ptr()),
        ..WINTRUST_FILE_INFO::default()
    };
    let mut data = WINTRUST_DATA {
        cbStruct: size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        fdwRevocationChecks: WTD_REVOKE_NONE,
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 { pFile: &mut file },
        dwStateAction: WTD_STATEACTION_VERIFY,
        dwProvFlags: WTD_SAFER_FLAG,
        ..WINTRUST_DATA::default()
    };
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    // SAFETY: `data` points at `file`, which points at `wide`; all three
    // live until after the closing call below. No window: no UI.
    let code = unsafe { WinVerifyTrust(HWND::default(), &mut action, (&raw mut data).cast()) };
    data.dwStateAction = WTD_STATEACTION_CLOSE;
    // SAFETY: as above; this releases the state the first call kept.
    let _ = unsafe { WinVerifyTrust(HWND::default(), &mut action, (&raw mut data).cast()) };
    let (trusted, reason) = trust_reason(code);
    SignatureStatus { trusted, reason }
}

/// The Windows side of every `macronaut-shell` platform trait this crate
/// implements.
#[derive(Clone, Copy, Debug, Default)]
pub struct WinPlatform;

impl ProcessProbe for WinPlatform {
    fn is_alive(&self, pid: u32) -> bool {
        is_alive(pid)
    }
}

impl Notifier for WinPlatform {
    fn error(&self, title: &str, message: &str) {
        error_box(title, message);
    }
}

impl PackageIdentity for WinPlatform {
    fn has_package_identity(&self) -> bool {
        package_full_name().is_some()
    }
}

impl SignatureCheck for WinPlatform {
    fn status(&self, path: &Path) -> SignatureStatus {
        signature_status(path)
    }
}

unsafe extern "system" fn own_rect_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    // SAFETY: `lparam` is the Vec that `own_window_rects` passed in, alive
    // and not otherwise borrowed for the whole EnumWindows call.
    let rects = unsafe { &mut *(lparam.0 as *mut Vec<[i32; 4]>) };
    let mut pid = 0u32;
    // SAFETY: `hwnd` comes from EnumWindows; `pid` is writable.
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    // SAFETY: any window handle is accepted.
    let shown = unsafe { IsWindowVisible(hwnd) }.as_bool() && !unsafe { IsIconic(hwnd) }.as_bool();
    if pid == current_pid() && shown {
        let mut r = RECT::default();
        // SAFETY: `r` is a live, writable RECT; a stale handle is an Err.
        if unsafe { GetWindowRect(hwnd, &mut r) }.is_ok() {
            rects.push([r.left, r.top, r.right, r.bottom]);
        }
    }
    BOOL(1)
}

/// Where this process's visible top-level windows are: left, top, right,
/// bottom in virtual-desktop pixels (physical in this per-monitor-aware
/// process). Minimised and hidden windows are left out.
pub fn own_window_rects() -> Vec<[i32; 4]> {
    let mut rects: Vec<[i32; 4]> = Vec::new();
    // SAFETY: the callback only runs during this call, while `rects` lives.
    let _ = unsafe { EnumWindows(Some(own_rect_proc), LPARAM(&raw mut rects as isize)) };
    rects
}

/// Where the window in front is: left, top, right, bottom in virtual-desktop
/// pixels. `None` when no window is in front, it is minimised, or it is one
/// of Macronaut's own.
pub fn foreground_window_rect() -> Option<[i32; 4]> {
    // SAFETY: no arguments; only reads state.
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.is_invalid() {
        return None;
    }
    let mut pid = 0u32;
    // SAFETY: `pid` is writable; a stale handle gives 0.
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    // SAFETY: any window handle is accepted.
    if pid == 0 || pid == current_pid() || unsafe { IsIconic(hwnd) }.as_bool() {
        return None;
    }
    let mut r = RECT::default();
    // SAFETY: `r` is a live, writable RECT; a stale handle is an Err.
    unsafe { GetWindowRect(hwnd, &mut r) }.ok()?;
    Some([r.left, r.top, r.right, r.bottom])
}

/// The window in front: its program's file name (`notepad.exe`) and its
/// window class (`#32770` for a dialog box). Both are the same in every
/// Windows language, unlike titles and button labels. `None` when no
/// window is in front or it is one of Macronaut's own.
pub fn foreground_window_facts() -> Option<(String, String)> {
    // SAFETY: no arguments; only reads state.
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.is_invalid() {
        return None;
    }
    let mut pid = 0u32;
    // SAFETY: `pid` is writable; a stale handle gives 0.
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    if pid == 0 || pid == current_pid() {
        return None;
    }
    let mut class = [0u16; 256];
    // SAFETY: `class` is writable for its whole length, which is passed along.
    let n = unsafe { GetClassNameW(hwnd, &mut class) };
    let class = String::from_utf16_lossy(class.get(..usize::try_from(n).ok()?)?);
    Some((program_file_name(pid).unwrap_or_default(), class))
}

/// Whether the window in front is maximised. `None` when no window is in
/// front or it is one of Macronaut's own.
pub fn foreground_maximized() -> Option<bool> {
    // SAFETY: no arguments; only reads state.
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.is_invalid() {
        return None;
    }
    let mut pid = 0u32;
    // SAFETY: `pid` is writable; a stale handle gives 0.
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    if pid == 0 || pid == current_pid() {
        return None;
    }
    // SAFETY: a stale handle makes IsZoomed return false.
    Some(unsafe { IsZoomed(hwnd) }.as_bool())
}

/// Whether the desktop point `(x, y)` (virtual-desktop pixels) shows the
/// window in front, rather than a window on top of it (an always-on-top
/// panel, a pop-up of another program). Click-through overlays do not count
/// as covering: the point belongs to whatever a click there would reach.
pub fn front_window_at(x: i32, y: i32) -> bool {
    // SAFETY: no arguments; only reads state.
    let front = unsafe { GetForegroundWindow() };
    if front.is_invalid() {
        return false;
    }
    // SAFETY: any point is accepted; no window there gives a null handle.
    let hit = unsafe { WindowFromPoint(POINT { x, y }) };
    if hit.is_invalid() {
        return false;
    }
    // SAFETY: the handle came from the system a moment ago; a stale one
    // gives a null root.
    let a = unsafe { GetAncestor(hit, GA_ROOT) };
    // SAFETY: as above.
    let b = unsafe { GetAncestor(front, GA_ROOT) };
    !a.is_invalid() && a == b
}

/// The file name of a process's program, `None` when it cannot be read
/// (a protected process).
fn program_file_name(pid: u32) -> Option<String> {
    // SAFETY: OpenProcess only reads its arguments; failure is an Err.
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let mut buf = vec![0u16; 1024];
    let mut len = buf.len() as u32;
    // SAFETY: `buf` holds `len` writable u16s; `len` is writable.
    let ok = unsafe {
        QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
    }
    .is_ok();
    // SAFETY: the handle was opened above and is closed once.
    let _ = unsafe { CloseHandle(handle) };
    if !ok {
        return None;
    }
    let path = String::from_utf16_lossy(buf.get(..len as usize)?);
    Path::new(&path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_process_lives_and_a_finished_one_does_not() {
        assert!(is_alive(current_pid()));
        assert!(!wait_for_exit(current_pid(), Duration::from_millis(10)));
        let mut child = std::process::Command::new("cmd")
            .args(["/C", "exit 0"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let pid = child.id();
        let _ = child.wait();
        assert!(wait_for_exit(pid, Duration::from_secs(5)));
        // Pid 0 is the idle process, which cannot be opened.
        assert!(!is_alive(0));
    }

    #[test]
    fn a_second_claim_of_the_mutex_is_refused_until_released() {
        let name = format!("Local\\Macronaut.Test.{}", current_pid());
        let first = single_instance(&name);
        assert!(matches!(first, Instance::First(_)));
        assert!(matches!(single_instance(&name), Instance::Second));
        drop(first);
        assert!(matches!(single_instance(&name), Instance::First(_)));
    }

    #[test]
    fn a_later_launch_asking_to_show_reaches_the_listener() {
        let name = format!("Local\\Macronaut.Test.Show.{}", current_pid());
        assert!(!signal_show(&name), "nobody listens yet");
        let (tx, rx) = std::sync::mpsc::channel();
        assert!(listen_for_show(&name, move || {
            let _ = tx.send(());
        }));
        assert!(signal_show(&name));
        assert!(rx.recv_timeout(Duration::from_secs(5)).is_ok());
    }

    #[test]
    fn a_test_process_has_no_package_and_no_rival_window() {
        assert_eq!(package_full_name(), None);
        assert!(!WinPlatform.has_package_identity());
        assert_eq!(
            find_window("Macronaut test window that does not exist"),
            None
        );
    }

    #[test]
    fn signatures() {
        let missing = signature_status(Path::new(r"C:\does-not-exist\x.exe"));
        assert!(!missing.trusted);
        // Windows' own binaries carry catalog signatures, not always
        // embedded ones; this crate's test binary carries none at all.
        let me = std::env::current_exe().unwrap();
        let s = signature_status(&me);
        assert!(!s.trusted);
        assert_eq!(s.reason, "not signed");
        assert!(trust_reason(0).0);
        assert_eq!(trust_reason(0x800B_0100_u32 as i32).1, "not signed");
        assert!(trust_reason(0x1234).1.contains("0x00001234"));
    }

    #[test]
    fn a_genuinely_signed_binary_is_trusted() {
        let candidates = [
            r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
            r"C:\Program Files\Windows Defender\MpCmdRun.exe",
        ];
        let Some(path) = candidates.iter().map(Path::new).find(|p| p.is_file()) else {
            return;
        };
        let s = signature_status(path);
        assert!(s.trusted, "{}: {}", path.display(), s.reason);
    }
}
