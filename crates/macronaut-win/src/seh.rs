// SPDX-License-Identifier: GPL-3.0-or-later
//! The last word of a process that dies in native code: an unhandled
//! structured exception (an access violation in a driver call, say) never
//! reaches Rust's panic hook, so the session would be harvested as a silent
//! exit. This filter writes one line naming the exception and where it
//! happened into the session's `.native` file, which the next start's
//! harvest puts into the report.
//!
//! The filter runs on a dying process: it allocates nothing, takes no lock
//! and touches only a path prepared at install time.

use std::fmt::Write as _;
use std::path::Path;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use windows::Win32::Foundation::{CloseHandle, GENERIC_WRITE};
use windows::Win32::Storage::FileSystem::{
    CREATE_ALWAYS, CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, WriteFile,
};
use windows::Win32::System::Diagnostics::Debug::{
    EXCEPTION_CONTINUE_SEARCH, EXCEPTION_POINTERS, SetUnhandledExceptionFilter,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::core::PCWSTR;

/// The `.native` file, NUL-terminated, fixed at install.
static NATIVE_FILE: OnceLock<Vec<u16>> = OnceLock::new();
/// Off after a clean exit, so a fault during teardown leaves no stray file
/// beside a session that no longer exists.
static ARMED: AtomicBool = AtomicBool::new(false);

/// Write a native fault into `native_file` from now on. The path can be set
/// once per process (one session per process); a second call only re-arms.
/// Returns whether the filter is armed for `native_file`.
pub fn install(native_file: &Path) -> bool {
    use std::os::windows::ffi::OsStrExt;
    let wide: Vec<u16> = native_file
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let same = NATIVE_FILE.get_or_init(|| wide.clone()) == &wide;
    if same {
        ARMED.store(true, Ordering::SeqCst);
        // SAFETY: `filter` matches LPTOP_LEVEL_EXCEPTION_FILTER and stays
        // valid for the life of the process. The previous filter is
        // dropped on purpose: this one is the process's last word.
        let _ = unsafe { SetUnhandledExceptionFilter(Some(filter)) };
    }
    same
}

/// Stop writing: the session ended cleanly.
pub fn disarm() {
    ARMED.store(false, Ordering::SeqCst);
}

/// Whether a fault would be written now.
pub fn is_armed() -> bool {
    ARMED.load(Ordering::SeqCst)
}

/// Common exception codes by name.
pub fn exception_name(code: u32) -> &'static str {
    match code {
        0xC000_0005 => "access violation",
        0xC000_00FD => "stack overflow",
        0xC000_0094 => "integer divide by zero",
        0xC000_001D => "illegal instruction",
        0xC000_0096 => "privileged instruction",
        0xC000_0409 => "stack buffer overrun",
        0xC000_0374 => "heap corruption",
        0xC000_0006 => "in-page error",
        0x8000_0003 => "breakpoint",
        _ => "unknown exception",
    }
}

/// A fixed buffer that `write!` can fill without allocating; text past the
/// end is cut off.
pub struct StackText<const N: usize> {
    buf: [u8; N],
    len: usize,
}

impl<const N: usize> StackText<N> {
    /// An empty buffer.
    pub const fn new() -> Self {
        StackText {
            buf: [0; N],
            len: 0,
        }
    }
    /// The bytes written.
    pub fn bytes(&self) -> &[u8] {
        self.buf.get(..self.len).unwrap_or_default()
    }
}

impl<const N: usize> Default for StackText<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> std::fmt::Write for StackText<N> {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        for &b in s.as_bytes() {
            match self.buf.get_mut(self.len) {
                Some(slot) => {
                    *slot = b;
                    self.len += 1;
                }
                None => return Err(std::fmt::Error),
            }
        }
        Ok(())
    }
}

/// The line written for a fault with `code` at `address`, with the offset
/// into the exe when the address lies in it (`base` is the exe's load
/// address; 0 when unknown).
pub fn describe<const N: usize>(out: &mut StackText<N>, code: u32, address: usize, base: usize) {
    let _ = write!(
        out,
        "Windows fatal exception: {} (0x{code:08X})\n  at 0x{address:016X}",
        exception_name(code)
    );
    // An exe image is far smaller than this; an address past it is in a
    // DLL and an offset from the exe would mislead.
    const IMAGE_SPAN: usize = 0x1000_0000;
    if base != 0 && address >= base && address - base < IMAGE_SPAN {
        let _ = write!(out, " (Macronaut.exe+0x{:X})", address - base);
    }
    let _ = out.write_str("\n");
}

unsafe extern "system" fn filter(info: *const EXCEPTION_POINTERS) -> i32 {
    if !ARMED.load(Ordering::SeqCst) {
        return EXCEPTION_CONTINUE_SEARCH;
    }
    let Some(path) = NATIVE_FILE.get() else {
        return EXCEPTION_CONTINUE_SEARCH;
    };
    // SAFETY: the system passes a valid EXCEPTION_POINTERS or null, which
    // `as_ref` checks.
    let pointers = unsafe { info.as_ref() };
    // SAFETY: the record pointer of a valid EXCEPTION_POINTERS is valid or
    // null, which `as_ref` checks.
    let record = pointers.and_then(|i| unsafe { i.ExceptionRecord.as_ref() });
    let (code, address) = record.map_or((0, 0), |r| {
        (r.ExceptionCode.0 as u32, r.ExceptionAddress as usize)
    });
    // SAFETY: a null name asks for the exe's own module; nothing is freed.
    let base = unsafe { GetModuleHandleW(PCWSTR::null()) }.map_or(0, |h| h.0 as usize);
    let mut text = StackText::<256>::new();
    describe(&mut text, code, address, base);
    // SAFETY: `path` is NUL-terminated and lives for the process.
    let file = unsafe {
        CreateFileW(
            PCWSTR(path.as_ptr()),
            GENERIC_WRITE.0,
            FILE_SHARE_READ,
            None,
            CREATE_ALWAYS,
            FILE_ATTRIBUTE_NORMAL,
            None,
        )
    };
    if let Ok(h) = file {
        // SAFETY: `h` is the file just opened; the buffer is on the stack.
        let _ = unsafe { WriteFile(h, Some(text.bytes()), None, None) };
        // SAFETY: closes the handle opened above, once.
        let _ = unsafe { CloseHandle(h) };
    }
    EXCEPTION_CONTINUE_SEARCH
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fault_reads_as_one_line_with_its_place_in_the_exe() {
        let mut t = StackText::<256>::new();
        describe(&mut t, 0xC000_0005, 0x7FF6_0000_1234, 0x7FF6_0000_0000);
        assert_eq!(
            std::str::from_utf8(t.bytes()).unwrap(),
            "Windows fatal exception: access violation (0xC0000005)\n  \
             at 0x00007FF600001234 (Macronaut.exe+0x1234)\n"
        );
        let mut t = StackText::<256>::new();
        describe(&mut t, 0x1234, 0x10, 0x7FF6_0000_0000);
        let s = std::str::from_utf8(t.bytes()).unwrap();
        assert!(s.contains("unknown exception (0x00001234)"));
        assert!(!s.contains("Macronaut.exe+"), "outside the exe: no offset");
    }

    #[test]
    fn a_full_buffer_cuts_instead_of_overflowing() {
        let mut t = StackText::<8>::new();
        describe(&mut t, 0xC000_0005, 1, 0);
        assert_eq!(t.bytes(), b"Windows ");
    }

    #[test]
    fn arming_follows_install_and_disarm() {
        let dir = std::env::temp_dir().join(format!("mn-seh-{}", std::process::id()));
        let file = dir.join("session-1-2.native");
        assert!(install(&file));
        assert!(is_armed());
        assert!(!install(&dir.join("other.native")), "one path per process");
        disarm();
        assert!(!is_armed());
    }
}
