//! X11 input injection via libX11 + libXtst (Linux-only).
//!
//! Toto calls these through `toto_rt_x11_*` foreign functions
//! (declared in `gzv.std/ffi`, refused by the JIT like the other
//! blocking-capable pool surfaces — except these run inline: X11
//! calls are local-socket round-trips, never indefinite waits, so
//! they ride the worker like crypto, not the pool like DB).
//! Only long-stable, opaque-pointer-only APIs are used
//! (`XOpenDisplay`/`XCloseDisplay`/`XFlush`/`XKeysymToKeycode` and
//! the `XTestFake*Event` family).
//!
//! Threat model (see `SECURITY.md`): anyone who can run the program
//! can inject keystrokes, button clicks, and pointer motion as the
//! invoking user. Do NOT run untrusted `.gzv` programs. The XTEST
//! extension must be present on the server (`has_xtest`); Wayland
//! sessions need a separate host-side adapter — X11 injection does
//! not work there.
//!
//! Handles: open displays live in a process-global table keyed by a
//! counter; Toto names only the `u64` handle (never a raw pointer),
//! and `close` (or a second close naming the missing handle loudly)
//! frees the session — the same explicit-handle rule as TLS.

#[cfg(target_os = "linux")]
pub use inner::*;
#[cfg(target_os = "linux")]
mod inner {
    use std::collections::HashMap;
    use std::ffi::{CString, c_char, c_int, c_uint, c_ulong};
    use std::sync::{LazyLock, Mutex};

    enum Display {}

    unsafe extern "C" {
        fn XOpenDisplay(name: *const c_char) -> *mut Display;
        fn XCloseDisplay(d: *mut Display) -> c_int;
        fn XFlush(d: *mut Display) -> c_int;
        fn XKeysymToKeycode(d: *mut Display, keysym: c_ulong) -> c_uint;
        fn XTestFakeKeyEvent(
            d: *mut Display,
            keycode: c_uint,
            is_press: c_int,
            delay: c_ulong,
        ) -> c_int;
        fn XTestFakeButtonEvent(
            d: *mut Display,
            button: c_uint,
            is_press: c_int,
            delay: c_ulong,
        ) -> c_int;
        fn XTestFakeMotionEvent(
            d: *mut Display,
            screen: c_int,
            x: c_int,
            y: c_int,
            delay: c_ulong,
        ) -> c_int;
        fn XTestQueryExtension(
            d: *mut Display,
            event_basep: *mut c_int,
            error_basep: *mut c_int,
            majorp: *mut c_int,
            minorp: *mut c_int,
        ) -> c_int;
    }

    /// Open displays by handle (raw pointers never cross into Toto).
    static DISPLAYS: LazyLock<Mutex<HashMap<u64, usize>>> =
        LazyLock::new(|| Mutex::new(HashMap::new()));
    /// Next handle to hand out (0 is never a valid handle).
    static NEXT_HANDLE: LazyLock<Mutex<u64>> = LazyLock::new(|| Mutex::new(1));

    /// Look up a live display or fail loudly (never touch a stale
    /// handle after `close`).
    fn display_for(handle: u64) -> Result<*mut Display, String> {
        DISPLAYS
            .lock()
            .expect("x11 table lock")
            .get(&handle)
            .copied()
            .map(|addr| addr as *mut Display)
            .ok_or_else(|| format!("x11: unknown display handle {handle}"))
    }

    /// Open an X display (`None` = `$DISPLAY`). Returns the Toto handle.
    pub fn open(display: Option<&str>) -> Result<u64, String> {
        let name = match display {
            Some(s) if !s.is_empty() => {
                Some(CString::new(s).map_err(|_| "bad x11 display name (NUL byte)".to_string())?)
            }
            _ => None,
        };
        let ptr = name.as_ref().map_or(std::ptr::null(), |c| c.as_ptr());
        // SAFETY: `name` outlives the call; NULL selects $DISPLAY.
        let d = unsafe { XOpenDisplay(ptr) };
        if d.is_null() {
            // Read $DISPLAY for the message without allocating on failure paths elsewhere.
            let want = display.unwrap_or("$DISPLAY");
            return Err(format!("x11: cannot open display `{want}`"));
        }
        let mut next = NEXT_HANDLE.lock().expect("x11 handle lock");
        let handle = *next;
        *next = next.wrapping_add(1).max(1);
        DISPLAYS
            .lock()
            .expect("x11 table lock")
            .insert(handle, d as usize);
        Ok(handle)
    }

    /// Close a display, freeing the session. A second close (or an
    /// unknown handle) is a loud error, never a silent no-op. The
    /// handle is gone from the table either way.
    pub fn close(handle: u64) -> Result<(), String> {
        let addr = DISPLAYS
            .lock()
            .expect("x11 table lock")
            .remove(&handle)
            .ok_or_else(|| format!("x11: unknown display handle {handle}"))?;
        // SAFETY: live handle, single owner (removed from the table).
        unsafe {
            XCloseDisplay(addr as *mut Display);
        }
        Ok(())
    }

    /// Whether the XTEST extension is present on this display.
    pub fn has_xtest(handle: u64) -> Result<bool, String> {
        let d = display_for(handle)?;
        let (mut event, mut error, mut major, mut minor) = (0, 0, 0, 0);
        // SAFETY: `d` is live; out-params are stack ints.
        let r = unsafe {
            XTestQueryExtension(
                d,
                &mut event as *mut c_int,
                &mut error as *mut c_int,
                &mut major as *mut c_int,
                &mut minor as *mut c_int,
            )
        };
        Ok(r != 0)
    }

    /// Flush queued requests to the server (best-effort; errors
    /// surface on the next call).
    fn flush(d: *mut Display) {
        // SAFETY: `d` is live.
        unsafe {
            XFlush(d);
        }
    }

    /// Inject a key press (`press`) or release through XTEST, then flush.
    pub fn fake_key(handle: u64, keycode: u32, press: bool) -> Result<(), String> {
        let d = display_for(handle)?;
        // SAFETY: `d` is live; plain ints.
        let r = unsafe { XTestFakeKeyEvent(d, keycode as c_uint, c_int::from(press), 0) };
        flush(d);
        if r == 0 {
            return Err(format!("x11: fake key event refused (keycode {keycode})"));
        }
        Ok(())
    }

    /// Inject a pointer button press (`press`) or release through XTEST.
    pub fn fake_button(handle: u64, button: u32, press: bool) -> Result<(), String> {
        let d = display_for(handle)?;
        // SAFETY: `d` is live; plain ints.
        let r = unsafe { XTestFakeButtonEvent(d, button as c_uint, c_int::from(press), 0) };
        flush(d);
        if r == 0 {
            return Err(format!("x11: fake button event refused (button {button})"));
        }
        Ok(())
    }

    /// Move the pointer to (`x`, `y`) on `screen` through XTEST.
    pub fn fake_motion(handle: u64, screen: i32, x: i32, y: i32) -> Result<(), String> {
        let d = display_for(handle)?;
        // SAFETY: `d` is live; plain ints.
        let r = unsafe { XTestFakeMotionEvent(d, screen as c_int, x as c_int, y as c_int, 0) };
        flush(d);
        if r == 0 {
            return Err(format!("x11: fake motion event refused ({x},{y})"));
        }
        Ok(())
    }

    /// Map a keysym to the server's keycode for the current layout
    /// (0 = unmapped; Kontrol keeps layout tables above this).
    pub fn keysym_to_keycode(handle: u64, keysym: u64) -> Result<u32, String> {
        let d = display_for(handle)?;
        // SAFETY: `d` is live; plain int.
        let code = unsafe { XKeysymToKeycode(d, keysym as c_ulong) };
        Ok(code)
    }
}
