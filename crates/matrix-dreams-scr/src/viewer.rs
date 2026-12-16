//! Whom the trace look's intro greets and when its call came in: the
//! account's first name (or "Neo") and the local time at the start. The
//! name never goes to the log.

use matrix_dreams_core::trace::greeting_name;

/// Hand the viewer to the renderer (`matrix_dreams_gpu::set_viewer`), and
/// the season (`matrix_dreams_gpu::set_festive`): both from the start.
pub fn set() {
    let name = greeting_name(full_name().as_deref());
    tracing::info!(personal = name != "Neo", "the intro's greeting");
    let now = local_now();
    matrix_dreams_gpu::set_viewer(&name, now);
    let festive = matrix_dreams_core::festive(now[0], now[1]);
    tracing::info!(festive, "the season");
    matrix_dreams_gpu::set_festive(festive);
}

/// The account's full name: on macOS the user record's, elsewhere its
/// first GECOS field.
#[cfg(unix)]
fn full_name() -> Option<String> {
    // SAFETY: `passwd` is plain data (integers and pointers); all zeros is
    // a valid value, overwritten by `getpwuid_r`.
    let mut pwd: libc::passwd = unsafe { std::mem::zeroed() };
    let mut buf = vec![0 as libc::c_char; 4096];
    let mut out = std::ptr::null_mut();
    // SAFETY: every pointer is valid for the call; the strings it stores
    // in `pwd` point into `buf`, which outlives their use below.
    let rc = unsafe {
        libc::getpwuid_r(
            libc::getuid(),
            &mut pwd,
            buf.as_mut_ptr(),
            buf.len(),
            &mut out,
        )
    };
    if rc != 0 || out.is_null() || pwd.pw_gecos.is_null() {
        return None;
    }
    // SAFETY: `pw_gecos` is a NUL-terminated string inside `buf`.
    let gecos = unsafe { std::ffi::CStr::from_ptr(pwd.pw_gecos) }
        .to_str()
        .ok()?;
    if cfg!(target_os = "macos") {
        Some(gecos.to_string())
    } else {
        gecos.split(',').next().map(str::to_string)
    }
}

/// The account's display name: a domain account's from the directory,
/// otherwise the local or Microsoft account's full name.
#[cfg(windows)]
fn full_name() -> Option<String> {
    use windows_sys::Win32::NetworkManagement::NetManagement::{
        NetApiBufferFree, NetUserGetInfo, USER_INFO_10,
    };
    use windows_sys::Win32::Security::Authentication::Identity::{GetUserNameExW, NameDisplay};
    use windows_sys::Win32::System::WindowsProgramming::GetUserNameW;

    let mut buf = [0u16; 257];
    let mut len = buf.len() as u32;
    // SAFETY: `buf` holds `len` UTF-16 units; the call writes at most that
    // many and sets `len` to the count written, without the NUL.
    if unsafe { GetUserNameExW(NameDisplay, buf.as_mut_ptr(), &mut len) } {
        return Some(String::from_utf16_lossy(&buf[..len as usize]));
    }
    let mut len = buf.len() as u32;
    // SAFETY: as above; here `len` comes back counting the NUL.
    if unsafe { GetUserNameW(buf.as_mut_ptr(), &mut len) } == 0 {
        return None;
    }
    let mut info: *mut u8 = std::ptr::null_mut();
    // SAFETY: `buf` now holds the NUL-terminated account name; on success
    // `info` points to a USER_INFO_10 the system allocated.
    if unsafe { NetUserGetInfo(std::ptr::null(), buf.as_ptr(), 10, &mut info) } != 0
        || info.is_null()
    {
        return None;
    }
    // SAFETY: level 10 returns a USER_INFO_10 whose strings live in the
    // same buffer, NUL-terminated; read before the buffer is freed.
    unsafe {
        let full = (*info.cast::<USER_INFO_10>()).usri10_full_name;
        let len = if full.is_null() {
            0
        } else {
            (0..).take_while(|&i| *full.add(i) != 0).count()
        };
        let name =
            (len > 0).then(|| String::from_utf16_lossy(std::slice::from_raw_parts(full, len)));
        NetApiBufferFree(info.cast());
        name
    }
}

#[cfg(not(any(unix, windows)))]
fn full_name() -> Option<String> {
    None
}

/// The local time: month, day, year, hour, minute, second.
#[cfg(unix)]
fn local_now() -> [u32; 6] {
    // SAFETY: `time` with a null pointer only returns the time.
    let t = unsafe { libc::time(std::ptr::null_mut()) };
    // SAFETY: `tm` is plain data; all zeros is valid.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: both pointers are valid; `localtime_r` writes only `tm`.
    if unsafe { libc::localtime_r(&t, &mut tm) }.is_null() {
        return matrix_dreams_core::trace::FILM_CALL;
    }
    [
        tm.tm_mon as u32 + 1,
        tm.tm_mday as u32,
        (tm.tm_year + 1900) as u32,
        tm.tm_hour as u32,
        tm.tm_min as u32,
        tm.tm_sec as u32,
    ]
}

/// The local time: month, day, year, hour, minute, second.
#[cfg(windows)]
fn local_now() -> [u32; 6] {
    use windows_sys::Win32::Foundation::SYSTEMTIME;
    use windows_sys::Win32::System::SystemInformation::GetLocalTime;
    // SAFETY: `SYSTEMTIME` is plain data; all zeros is valid.
    let mut st: SYSTEMTIME = unsafe { std::mem::zeroed() };
    // SAFETY: `st` is valid for the call to fill.
    unsafe { GetLocalTime(&mut st) };
    [
        st.wMonth, st.wDay, st.wYear, st.wHour, st.wMinute, st.wSecond,
    ]
    .map(u32::from)
}

#[cfg(not(any(unix, windows)))]
fn local_now() -> [u32; 6] {
    matrix_dreams_core::trace::FILM_CALL
}
