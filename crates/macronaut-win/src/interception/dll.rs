// SPDX-License-Identifier: GPL-3.0-or-later
//! `interception.dll`, loaded at run time so the app starts and runs
//! without it; only this backend then reports itself unavailable.

use std::path::Path;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{FreeLibrary, HMODULE};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_APPLICATION_DIR, LOAD_LIBRARY_SEARCH_DEFAULT_DIRS,
    LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows::core::{HSTRING, PCSTR};

use super::{DeviceClass, Driver, InterceptionError, KeyStroke, MouseStroke};

type Context = *mut core::ffi::c_void;
type Predicate = unsafe extern "C" fn(device: i32) -> i32;

/// `InterceptionStroke`: room for the larger of the two stroke kinds.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct RawStroke([u32; 5]);

const _: () = assert!(size_of::<RawStroke>() == size_of::<MouseStroke>());
const _: () = assert!(size_of::<KeyStroke>() <= size_of::<RawStroke>());

/// `INTERCEPTION_FILTER_KEY_DOWN`.
const FILTER_KEY_DOWN: u16 = 0x01;
/// `INTERCEPTION_FILTER_MOUSE_LEFT_BUTTON_DOWN`.
const FILTER_MOUSE_LEFT_DOWN: u16 = 0x01;

/// The DLL's exports this crate uses.
#[derive(Clone, Copy)]
struct Api {
    create_context: unsafe extern "C" fn() -> Context,
    destroy_context: unsafe extern "C" fn(Context),
    set_filter: unsafe extern "C" fn(Context, Predicate, u16),
    wait_with_timeout: unsafe extern "C" fn(Context, u32) -> i32,
    send: unsafe extern "C" fn(Context, i32, *const RawStroke, u32) -> i32,
    receive: unsafe extern "C" fn(Context, i32, *mut RawStroke, u32) -> i32,
    get_hardware_id: unsafe extern "C" fn(Context, i32, *mut core::ffi::c_void, u32) -> u32,
    is_keyboard: Predicate,
    is_mouse: Predicate,
}

/// The loaded DLL. Freed on drop.
struct Library {
    module: HMODULE,
    api: Api,
}

impl Library {
    fn load(path: Option<&Path>) -> Result<Library, InterceptionError> {
        let (name, flags) = match path {
            Some(p) => (
                HSTRING::from(p.as_os_str()),
                LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS,
            ),
            // The exe's own folder and System32 only: never the current
            // directory, where anyone could drop a DLL of that name.
            None => (
                HSTRING::from("interception.dll"),
                LOAD_LIBRARY_SEARCH_APPLICATION_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
            ),
        };
        // SAFETY: `name` is a valid NUL-terminated wide string that outlives
        // the call; no file handle is passed.
        let module = unsafe { LoadLibraryExW(&name, None, flags) }
            .map_err(|e| InterceptionError::Dll(e.message()))?;
        match resolve_api(module) {
            Some(api) => Ok(Library { module, api }),
            None => {
                // SAFETY: `module` was loaded just above and nothing from it
                // is in use.
                let _ = unsafe { FreeLibrary(module) };
                Err(InterceptionError::Dll(
                    "an export of interception.dll is missing".into(),
                ))
            }
        }
    }
}

impl Drop for Library {
    fn drop(&mut self) {
        // SAFETY: the module was loaded by `Library::load`, and every context
        // created from it has been destroyed by the time the library drops
        // (`Interception` destroys its context before dropping this field).
        let _ = unsafe { FreeLibrary(self.module) };
    }
}

/// Look up one export as the function type `F`.
///
/// # Safety
///
/// `F` must be the export's real signature: a function pointer type with
/// the C ABI the DLL was built with.
unsafe fn export<F: Copy>(module: HMODULE, name: &'static [u8]) -> Option<F> {
    debug_assert!(name.ends_with(&[0]));
    debug_assert_eq!(size_of::<F>(), size_of::<usize>());
    // SAFETY: `name` is a NUL-terminated byte string with static lifetime.
    let f = unsafe { GetProcAddress(module, PCSTR(name.as_ptr())) }?;
    // SAFETY: the caller guarantees `F` is this export's function pointer
    // type, and a function pointer has the size of `usize` (checked above).
    Some(unsafe { std::mem::transmute_copy::<unsafe extern "system" fn() -> isize, F>(&f) })
}

fn resolve_api(module: HMODULE) -> Option<Api> {
    // SAFETY (every call below): the types are the prototypes of
    // `interception.h`; the DLL is built for the C calling convention, which
    // `extern "C"` names on every Windows target.
    Some(Api {
        // SAFETY: see above.
        create_context: unsafe { export(module, b"interception_create_context\0")? },
        // SAFETY: see above.
        destroy_context: unsafe { export(module, b"interception_destroy_context\0")? },
        // SAFETY: see above.
        set_filter: unsafe { export(module, b"interception_set_filter\0")? },
        // SAFETY: see above.
        wait_with_timeout: unsafe { export(module, b"interception_wait_with_timeout\0")? },
        // SAFETY: see above.
        send: unsafe { export(module, b"interception_send\0")? },
        // SAFETY: see above.
        receive: unsafe { export(module, b"interception_receive\0")? },
        // SAFETY: see above.
        get_hardware_id: unsafe { export(module, b"interception_get_hardware_id\0")? },
        // SAFETY: see above.
        is_keyboard: unsafe { export(module, b"interception_is_keyboard\0")? },
        // SAFETY: see above.
        is_mouse: unsafe { export(module, b"interception_is_mouse\0")? },
    })
}

/// The DLL's device number for a slot: the C API counts from 1.
fn device(slot: u8) -> i32 {
    i32::from(slot) + 1
}

/// The slot of a DLL device number.
fn slot(device: i32) -> Option<u8> {
    u8::try_from(device - 1).ok().filter(|s| *s < 20)
}

/// An open driver context.
pub struct Interception {
    context: Context,
    // Declared after `context` so the library outlives it on drop.
    lib: Library,
}

// SAFETY: the context is a heap block of device handles owned by this value
// alone; the driver calls have no thread affinity, and `&mut self` on every
// sending method keeps two threads from using it at once.
unsafe impl Send for Interception {}

impl Interception {
    /// Load the DLL (from `dll`, or the exe's folder and System32) and open
    /// the driver.
    pub fn open(dll: Option<&Path>) -> Result<Interception, InterceptionError> {
        let lib = Library::load(dll)?;
        // SAFETY: the export takes no arguments; a null result means the
        // driver's device objects could not be opened.
        let context = unsafe { (lib.api.create_context)() };
        if context.is_null() {
            return Err(InterceptionError::DriverMissing);
        }
        Ok(Interception { context, lib })
    }

    /// Whether the DLL loads and the driver answers.
    pub fn available(dll: Option<&Path>) -> bool {
        Interception::open(dll).is_ok()
    }

    /// The hardware ID of a slot's device, exactly as the driver reports it
    /// (several NUL-separated IDs), or `None` when nothing is attached.
    pub fn hardware_id(&self, slot: u8) -> Option<String> {
        let mut buf = [0u16; 512];
        let bytes = u32::try_from(size_of_val(&buf)).unwrap_or(0);
        // SAFETY: the context is open; `buf` is writable for `bytes` bytes.
        let n = unsafe {
            (self.lib.api.get_hardware_id)(
                self.context,
                device(slot),
                buf.as_mut_ptr().cast(),
                bytes,
            )
        };
        let units = usize::try_from(n).ok()? / 2;
        if units == 0 {
            return None;
        }
        Some(String::from_utf16_lossy(buf.get(..units)?))
    }

    fn send_raw(&mut self, slot: u8, stroke: &RawStroke) -> Result<(), InterceptionError> {
        // SAFETY: the context is open and `stroke` points at one stroke.
        let n = unsafe { (self.lib.api.send)(self.context, device(slot), stroke, 1) };
        if n == 1 {
            Ok(())
        } else {
            Err(InterceptionError::SendFailed)
        }
    }

    /// Wait up to `timeout` for one real key-down (keyboard) or left-button
    /// press (mouse) and report the slot and hardware ID of the device it
    /// came from. Every captured stroke is sent on first, so the keyboard
    /// and mouse keep working while this listens. Uses its own context, so
    /// the filter ends with it.
    pub fn identify(
        dll: Option<&Path>,
        class: DeviceClass,
        timeout: Duration,
    ) -> Result<Option<(u8, String)>, InterceptionError> {
        let mut ctx = Interception::open(dll)?;
        let (predicate, filter) = match class {
            DeviceClass::Keyboard => (ctx.lib.api.is_keyboard, FILTER_KEY_DOWN),
            DeviceClass::Mouse => (ctx.lib.api.is_mouse, FILTER_MOUSE_LEFT_DOWN),
        };
        // SAFETY: the context is open and the predicate is the DLL's own.
        unsafe { (ctx.lib.api.set_filter)(ctx.context, predicate, filter) };
        let deadline = Instant::now() + timeout;
        let mut found = None;
        while found.is_none() {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            let ms = u32::try_from(left.as_millis().min(250)).unwrap_or(250);
            // SAFETY: the context is open.
            let dev = unsafe { (ctx.lib.api.wait_with_timeout)(ctx.context, ms) };
            let Some(s) = slot(dev) else { continue };
            let mut stroke = RawStroke::default();
            // SAFETY: the context is open and `stroke` has room for one stroke.
            let n = unsafe { (ctx.lib.api.receive)(ctx.context, dev, &mut stroke, 1) };
            if n <= 0 {
                continue;
            }
            // Pass it through first: never eat the user's input.
            if let Err(e) = ctx.send_raw(s, &stroke) {
                tracing::warn!("could not pass a captured stroke on: {e}");
            }
            if DeviceClass::of_slot(s) == Some(class) {
                found = ctx.hardware_id(s).map(|h| (s, h));
            }
        }
        // SAFETY: the context is open; filter 0 stops capturing.
        unsafe { (ctx.lib.api.set_filter)(ctx.context, predicate, 0) };
        Ok(found)
    }
}

impl Drop for Interception {
    fn drop(&mut self) {
        // SAFETY: the context was created by `open` and is destroyed once.
        unsafe { (self.lib.api.destroy_context)(self.context) };
    }
}

fn to_raw<T: Copy>(stroke: T) -> RawStroke {
    let mut raw = RawStroke::default();
    let n = size_of::<T>().min(size_of::<RawStroke>());
    // SAFETY: both are plain-old-data `repr(C)` values; `n` bytes fit in both.
    unsafe {
        std::ptr::copy_nonoverlapping(
            (&raw const stroke).cast::<u8>(),
            (&raw mut raw).cast::<u8>(),
            n,
        );
    }
    raw
}

impl Driver for Interception {
    fn attached(&mut self, class: DeviceClass) -> Vec<(u8, String)> {
        class
            .slots()
            .filter_map(|s| self.hardware_id(s).map(|h| (s, h)))
            .collect()
    }

    fn send_key(&mut self, slot: u8, stroke: KeyStroke) -> Result<(), InterceptionError> {
        self.send_raw(slot, &to_raw(stroke))
    }

    fn send_mouse(&mut self, slot: u8, stroke: MouseStroke) -> Result<(), InterceptionError> {
        self.send_raw(slot, &to_raw(stroke))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slots_and_devices_are_one_apart() {
        assert_eq!(device(0), 1);
        assert_eq!(device(19), 20);
        assert_eq!(slot(1), Some(0));
        assert_eq!(slot(20), Some(19));
        assert_eq!(slot(0), None);
        assert_eq!(slot(21), None);
    }

    #[test]
    fn strokes_keep_the_c_layout() {
        assert_eq!(size_of::<KeyStroke>(), 8);
        assert_eq!(size_of::<MouseStroke>(), 20);
        let raw = to_raw(KeyStroke {
            code: 0x11,
            state: 3,
            information: 0,
        });
        assert_eq!(raw.0[0], 0x0003_0011);
        let raw = to_raw(MouseStroke {
            state: 0x400,
            flags: 0,
            rolling: -120,
            x: 7,
            y: 0,
            information: 0,
        });
        assert_eq!(raw.0[0], 0x400);
        assert_eq!(raw.0[1] & 0xFFFF, 0xFF88);
        assert_eq!(raw.0[2], 7);
    }

    #[test]
    fn a_missing_dll_is_reported_not_fatal() {
        let r = Interception::open(Some(Path::new(r"C:\does-not-exist\interception.dll")));
        assert!(matches!(r, Err(InterceptionError::Dll(_))));
        // Whatever this machine has, asking must not panic.
        let _ = Interception::available(None);
    }
}
