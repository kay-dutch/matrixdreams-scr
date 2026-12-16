//! The Windows settings dialog (`/c`, the control panel's Settings
//! button): plain Win32 controls, the same rows as the macOS sheet.
//! Elsewhere `--configure` prints the settings file. From Drivey
//! (portions copyright (c) 2026 kay-dutch, MIT here).

#![cfg(windows)]

use anyhow::Result;
use matrix_dreams_core::Settings;
use matrix_dreams_core::effects::FREQUENCIES;
use matrix_dreams_core::film::{
    SPEEDS, VARIATIONS, variation_has_3d_effects, variation_index, variation_name,
};
use matrix_dreams_core::pace::SMOOTHNESSES;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, COLOR_BTNFACE, CreateFontW, DEFAULT_CHARSET,
    DEFAULT_PITCH, DeleteObject, EnumDisplayMonitors, FF_DONTCARE, FW_BOLD, FW_NORMAL,
    GetMonitorInfoW, GetSysColorBrush, HBRUSH, HDC, HFONT, HMONITOR, MONITORINFO,
    OUT_DEFAULT_PRECIS, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForSystem, GetDpiForWindow,
    SetProcessDpiAwarenessContext,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, BM_GETCHECK, BM_SETCHECK, BN_CLICKED, BS_AUTOCHECKBOX, BS_DEFPUSHBUTTON,
    BS_PUSHBUTTON, CB_ADDSTRING, CB_GETCURSEL, CB_SETCURSEL, CBN_SELCHANGE, CBS_DROPDOWNLIST,
    CreateWindowExW, DC_HASDEFID, DM_GETDEFID, DefWindowProcW, DestroyWindow, DispatchMessageW,
    GWLP_USERDATA, GetMessageW, GetSystemMetrics, GetWindowLongPtrW, HMENU, IDC_ARROW, IDC_HAND,
    IDCANCEL, IDOK, IsDialogMessageW, LoadCursorW, MB_ICONERROR, MB_OK, MONITORINFOF_PRIMARY, MSG,
    MessageBoxW, PostQuitMessage, RegisterClassW, SM_CXSCREEN, SM_CYSCREEN, STN_CLICKED,
    SW_SHOWNORMAL, SendMessageW, SetCursor, SetForegroundWindow, SetWindowLongPtrW, ShowWindow,
    TranslateMessage, WINDOW_EX_STYLE, WINDOW_STYLE, WM_CLOSE, WM_COMMAND, WM_CTLCOLORSTATIC,
    WM_DESTROY, WM_SETCURSOR, WM_SETFONT, WNDCLASSW, WS_CAPTION, WS_CHILD, WS_EX_DLGMODALFRAME,
    WS_OVERLAPPED, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
};

/// Static-control styles (`winuser.h`; windows-sys keeps them in a
/// module of their own).
const SS_LEFT: WINDOW_STYLE = 0x0000;
const SS_CENTER: WINDOW_STYLE = 0x0001;
const SS_RIGHT: WINDOW_STYLE = 0x0002;
const SS_NOTIFY: WINDOW_STYLE = 0x0100;
/// `BST_CHECKED`.
const CHECKED: usize = 1;

/// Control identifiers.
const ID_VARIATION: u16 = 100;
const ID_LINK: u16 = 107;
const ID_EFFECTS: u16 = 109;
const ID_FREQUENCY: u16 = 110;
const ID_SMOOTHNESS: u16 = 111;
const ID_SPEED: u16 = 112;
const ID_EFFECTS_3D: u16 = 113;
/// The screen checkboxes: `ID_SCREEN + index`.
const ID_SCREEN: u16 = 200;

/// Where the link goes.
const PATREON: &str = "https://patreon.com/k_dutch";

/// NUL-terminated UTF-16.
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// A monitor: its position on the desktop and whether it is the primary.
struct Monitor {
    x: i32,
    y: i32,
    primary: bool,
}

unsafe extern "system" fn collect_monitor(
    monitor: HMONITOR,
    _hdc: HDC,
    _rect: *mut windows_sys::Win32::Foundation::RECT,
    data: LPARAM,
) -> windows_sys::core::BOOL {
    let empty = windows_sys::Win32::Foundation::RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        rcMonitor: empty,
        rcWork: empty,
        dwFlags: 0,
    };
    // SAFETY: `info` is a sized MONITORINFO and `monitor` the handle the
    // enumeration passed.
    if unsafe { GetMonitorInfoW(monitor, &mut info) } != 0 {
        // SAFETY: `data` is the `&mut Vec<Monitor>` that `monitors` passed
        // to the enumeration, which outlives it.
        let list = unsafe { &mut *(data as *mut Vec<Monitor>) };
        list.push(Monitor {
            x: info.rcMonitor.left,
            y: info.rcMonitor.top,
            primary: info.dwFlags & MONITORINFOF_PRIMARY != 0,
        });
    }
    1
}

/// The monitors left to right (then top to bottom), as the saver counts
/// them (winit sorts its monitors the same way).
fn monitors() -> Vec<Monitor> {
    let mut list: Vec<Monitor> = Vec::new();
    // SAFETY: the callback only touches the vector passed through `data`
    // for the duration of the call.
    unsafe {
        EnumDisplayMonitors(
            std::ptr::null_mut(),
            std::ptr::null(),
            Some(collect_monitor),
            &mut list as *mut Vec<Monitor> as LPARAM,
        );
    }
    list.sort_by_key(|m| (m.x, m.y));
    if list.is_empty() {
        list.push(Monitor {
            x: 0,
            y: 0,
            primary: true,
        });
    }
    list
}

/// The dialog's state, hung on the window.
struct Dialog {
    /// Film and look, one list (`VARIATIONS`).
    variation: HWND,
    effects: HWND,
    frequency: HWND,
    smoothness: HWND,
    speed: HWND,
    effects_3d: HWND,
    /// One checkbox per screen, left to right.
    screens: Vec<HWND>,
    link: HWND,
    fonts: Vec<HFONT>,
    hand: windows_sys::Win32::UI::WindowsAndMessaging::HCURSOR,
    /// What the dialog started from.
    settings: Settings,
    /// Whether Save wrote the file (a `Cell`: the state is only ever
    /// reached through shared references, see `dialog`).
    saved: std::cell::Cell<bool>,
}

impl Dialog {
    /// The settings as the controls stand.
    fn read(&self) -> Settings {
        let pick = |combo: HWND| {
            // SAFETY: `combo` is a live combo box of this dialog.
            unsafe { SendMessageW(combo, CB_GETCURSEL, 0, 0) }.max(0) as usize
        };
        let mut s = self.settings.clone();
        (s.film, s.look) = VARIATIONS
            .get(pick(self.variation))
            .copied()
            .unwrap_or(VARIATIONS[0]);
        s.effects = self.effects_on();
        s.effect_frequency = FREQUENCIES
            .get(pick(self.frequency))
            .copied()
            .unwrap_or_default();
        s.smoothness = SMOOTHNESSES
            .get(pick(self.smoothness))
            .copied()
            .unwrap_or_default();
        s.speed = SPEEDS.get(pick(self.speed)).copied().unwrap_or_default();
        // SAFETY: a live checkbox of this dialog.
        s.effects_3d =
            unsafe { SendMessageW(self.effects_3d, BM_GETCHECK, 0, 0) as usize == CHECKED };
        s.monitors = self.screens_on();
        s.normalized()
    }

    /// Whether the effects checkbox is ticked.
    fn effects_on(&self) -> bool {
        // SAFETY: a live checkbox of this dialog.
        unsafe { SendMessageW(self.effects, BM_GETCHECK, 0, 0) as usize == CHECKED }
    }

    /// The effects switch only where the chosen variation has effects (the
    /// trace's are its intro; the corridor has none); the frequency only
    /// with timed effects, switched on.
    fn update_effects(&self) {
        // SAFETY: a live combo box of this dialog.
        let index = unsafe { SendMessageW(self.variation, CB_GETCURSEL, 0, 0) }.max(0) as usize;
        let (film, look) = VARIATIONS.get(index).copied().unwrap_or(VARIATIONS[0]);
        let preset = film.preset_in(look);
        let (has, timed) = (preset.has_effects(), preset.effects);
        // SAFETY: live controls of this dialog.
        unsafe {
            EnableWindow(self.effects, i32::from(has));
            // The frequency sets the one schedule of every effect: the
            // films' with Effects on, the column wave with 3D effects on.
            // SAFETY: a live checkbox of this dialog.
            let wave_on =
                preset.lift && SendMessageW(self.effects_3d, BM_GETCHECK, 0, 0) as usize == CHECKED;
            EnableWindow(
                self.frequency,
                i32::from((timed && self.effects_on()) || wave_on),
            );
            EnableWindow(
                self.effects_3d,
                i32::from(variation_has_3d_effects(film, look)),
            );
        }
    }

    /// The screen checkboxes' states.
    fn screens_on(&self) -> Vec<bool> {
        self.screens
            .iter()
            // SAFETY: live checkboxes of this dialog.
            .map(|&c| unsafe { SendMessageW(c, BM_GETCHECK, 0, 0) } as usize == CHECKED)
            .collect()
    }
}

/// The dialog the state hangs on, if the window has one yet.
unsafe fn dialog<'a>(hwnd: HWND) -> Option<&'a Dialog> {
    // SAFETY: GWLP_USERDATA holds either 0 (the messages that come while
    // `run` builds the window and its controls) or the `Box<Dialog>`
    // pointer `run` sets once they exist, and clears before freeing it.
    let p = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const Dialog;
    // SAFETY: as above.  Only shared references are handed out (the one
    // field that changes, `saved`, is a `Cell`), so the nested calls
    // Windows makes into the window procedure while a handler runs (Save
    // destroys the window, which sends WM_DESTROY at once) may hold
    // overlapping references; all on this one thread.
    unsafe { p.as_ref() }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: a window procedure called by the system on the dialog's
    // thread with that window's handle.
    let state = unsafe { dialog(hwnd) };
    match msg {
        WM_COMMAND => {
            let id = (wparam & 0xffff) as u16;
            let code = (wparam >> 16) as u16;
            match (id, code) {
                (ID_VARIATION, c) if u32::from(c) == CBN_SELCHANGE => {
                    if let Some(d) = state {
                        d.update_effects();
                    }
                }
                (ID_EFFECTS | ID_EFFECTS_3D, c) if u32::from(c) == BN_CLICKED => {
                    if let Some(d) = state {
                        d.update_effects();
                    }
                }
                (ID_LINK, c) if u32::from(c) == STN_CLICKED => {
                    let (verb, url) = (wide("open"), wide(PATREON));
                    // SAFETY: NUL-terminated strings; null parameters are
                    // allowed.
                    unsafe {
                        ShellExecuteW(
                            hwnd,
                            verb.as_ptr(),
                            url.as_ptr(),
                            std::ptr::null(),
                            std::ptr::null(),
                            SW_SHOWNORMAL,
                        );
                    }
                }
                // The screen boxes tick and untick freely, in any order,
                // and Save always saves: with none ticked, the first screen
                // is saved on (`Settings::normalized`, in `read`).
                (id, _) if i32::from(id) == IDOK => {
                    if let Some(d) = state {
                        let settings = d.read();
                        match settings.save() {
                            Ok(()) => {
                                tracing::info!(
                                    film = settings.film.number(),
                                    look = ?settings.look,
                                    "settings saved from the dialog"
                                );
                                d.saved.set(true);
                                // SAFETY: our own live window.
                                unsafe { DestroyWindow(hwnd) };
                            }
                            Err(e) => {
                                tracing::error!(error = %e, "saving settings");
                                let (text, title) =
                                    (wide(&format!("Could not save: {e}")), wide("Matrix Dreams"));
                                // SAFETY: NUL-terminated strings.
                                unsafe {
                                    MessageBoxW(
                                        hwnd,
                                        text.as_ptr(),
                                        title.as_ptr(),
                                        MB_OK | MB_ICONERROR,
                                    );
                                }
                            }
                        }
                    }
                }
                (id, _) if i32::from(id) == IDCANCEL => {
                    // SAFETY: our own live window.
                    unsafe { DestroyWindow(hwnd) };
                }
                _ => {}
            }
            0
        }
        WM_CTLCOLORSTATIC => {
            // The link in blue on the dialog's background.
            if state.is_some_and(|d| lparam as HWND == d.link) {
                let hdc = wparam as HDC;
                // SAFETY: `hdc` is the device context the system passes
                // for the static control being painted.
                unsafe {
                    SetTextColor(hdc, 0x00cc_6600);
                    SetBkMode(hdc, TRANSPARENT as i32);
                    return GetSysColorBrush(COLOR_BTNFACE) as LRESULT;
                }
            }
            // SAFETY: forwarding to the default procedure.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_SETCURSOR => {
            if let Some(d) = state
                && wparam as HWND == d.link
            {
                // SAFETY: a cursor handle loaded in `run`.
                unsafe { SetCursor(d.hand) };
                return 1;
            }
            // SAFETY: forwarding to the default procedure.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        DM_GETDEFID => (IDOK as LRESULT) | ((DC_HASDEFID as LRESULT) << 16),
        WM_CLOSE => {
            // SAFETY: our own live window.
            unsafe { DestroyWindow(hwnd) };
            0
        }
        WM_DESTROY => {
            // SAFETY: ends the message loop in `run`.
            unsafe { PostQuitMessage(0) };
            0
        }
        // SAFETY: forwarding to the default procedure.
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// Show the dialog over `parent` (the control panel's window, if the
/// host gave one) and run it to the end.  Returns whether Save was
/// pressed.
pub fn run(parent: Option<isize>) -> Result<bool> {
    let settings = Settings::load();
    // SAFETY: plain calls with no pointers (a failure to set the DPI
    // mode only means a scaled window).
    let (instance, dpi) = unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        (GetModuleHandleW(std::ptr::null()), GetDpiForSystem())
    };
    let scale = |x: i32| x * dpi as i32 / 96;
    let font = |points: i32, weight: i32, underline: bool| -> HFONT {
        let face = wide("Segoe UI");
        // SAFETY: a NUL-terminated face name; the other arguments are
        // plain numbers.
        unsafe {
            CreateFontW(
                -(points * dpi as i32 / 72),
                0,
                0,
                0,
                weight,
                0,
                u32::from(underline),
                0,
                u32::from(DEFAULT_CHARSET),
                u32::from(OUT_DEFAULT_PRECIS),
                u32::from(CLIP_DEFAULT_PRECIS),
                u32::from(CLEARTYPE_QUALITY),
                u32::from(DEFAULT_PITCH | FF_DONTCARE),
                face.as_ptr(),
            )
        }
    };
    let normal = font(9, FW_NORMAL as i32, false);
    let bold = font(11, FW_BOLD as i32, false);
    let small = font(8, FW_NORMAL as i32, true);
    let fine = font(8, FW_NORMAL as i32, false);

    let class_name = wide("MatrixDreamsConfigure");
    // SAFETY: the class name outlives the registration call; the
    // procedure is a valid `WNDPROC`; the background is a system colour
    // brush index as `winuser.h` allows.
    let class = unsafe {
        WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(wndproc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: instance,
            hIcon: std::ptr::null_mut(),
            hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
            hbrBackground: (COLOR_BTNFACE as usize + 1) as HBRUSH,
            lpszMenuName: std::ptr::null(),
            lpszClassName: class_name.as_ptr(),
        }
    };
    // SAFETY: a fully initialised class description.
    if unsafe { RegisterClassW(&class) } == 0 {
        anyhow::bail!("registering the dialog's window class");
    }

    // Layout in logical pixels.
    const WIDTH: i32 = 440;
    const MARGIN: i32 = 16;
    const LABEL_W: i32 = 150;
    const ROW: i32 = 34;
    let control_x = MARGIN + LABEL_W + 4;
    let control_w = WIDTH - MARGIN - control_x;
    let rows = 6;
    let all = monitors();
    let screen_rows = (all.len() as i32 - 1) / 4;
    let height = 48 + rows * ROW + 22 * screen_rows + 30 + 44 + 28;

    let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU;
    let ex_style: WINDOW_EX_STYLE = WS_EX_DLGMODALFRAME;
    let mut rect = windows_sys::Win32::Foundation::RECT {
        left: 0,
        top: 0,
        right: scale(WIDTH),
        bottom: scale(height),
    };
    // SAFETY: a valid rect pointer and plain styles.
    unsafe { AdjustWindowRectEx(&mut rect, style, 0, ex_style) };
    let (outer_w, outer_h) = (rect.right - rect.left, rect.bottom - rect.top);
    // SAFETY: plain queries.
    let (screen_w, screen_h) =
        unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
    let title = wide(&format!("Matrix Dreams v{}", env!("CARGO_PKG_VERSION")));
    let owner: HWND = parent.map_or(std::ptr::null_mut(), |h| h as HWND);
    // SAFETY: the class is registered and the strings are NUL-terminated;
    // `owner` is the handle the host passed or null.
    let hwnd = unsafe {
        CreateWindowExW(
            ex_style,
            class_name.as_ptr(),
            title.as_ptr(),
            style,
            ((screen_w - outer_w) / 2).max(0),
            ((screen_h - outer_h) / 2).max(0),
            outer_w,
            outer_h,
            owner,
            std::ptr::null_mut(),
            instance,
            std::ptr::null(),
        )
    };
    if hwnd.is_null() {
        anyhow::bail!("creating the dialog window");
    }

    let child = |class: &str,
                 text: &str,
                 style: WINDOW_STYLE,
                 id: u16,
                 x: i32,
                 y: i32,
                 w: i32,
                 h: i32|
     -> HWND {
        let (class, text) = (wide(class), wide(text));
        // SAFETY: `hwnd` is the live parent; strings are NUL-terminated;
        // the id travels in the menu slot as child windows require.
        let c = unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                text.as_ptr(),
                WS_CHILD | WS_VISIBLE | style,
                scale(x),
                scale(y),
                scale(w),
                scale(h),
                hwnd,
                id as usize as HMENU,
                instance,
                std::ptr::null(),
            )
        };
        // SAFETY: a live child; the font handle stays valid until `run`
        // deletes it after the window is gone.
        unsafe { SendMessageW(c, WM_SETFONT, normal as usize, 1) };
        c
    };
    let combo = |id: u16, y: i32, items: &[String], selected: usize| -> HWND {
        let c = child(
            "COMBOBOX",
            "",
            CBS_DROPDOWNLIST as WINDOW_STYLE | WS_VSCROLL | WS_TABSTOP,
            id,
            control_x,
            y,
            control_w,
            ROW * 8,
        );
        for item in items {
            let item = wide(item);
            // SAFETY: a live combo box and a NUL-terminated string.
            unsafe { SendMessageW(c, CB_ADDSTRING, 0, item.as_ptr() as LPARAM) };
        }
        // SAFETY: a live combo box.
        unsafe { SendMessageW(c, CB_SETCURSEL, selected, 0) };
        c
    };
    let label = |text: &str, y: i32| {
        child("STATIC", text, SS_LEFT, 0, MARGIN, y + 6, LABEL_W, 20);
    };

    let heading = child(
        "STATIC",
        &format!("Matrix Dreams v{}", env!("CARGO_PKG_VERSION")),
        SS_CENTER,
        0,
        MARGIN,
        12,
        WIDTH - 2 * MARGIN,
        24,
    );
    // SAFETY: a live child and a font that outlives the window.
    unsafe { SendMessageW(heading, WM_SETFONT, bold as usize, 1) };

    let mut y = 48;
    label("Show", y);
    let variation_items: Vec<String> = VARIATIONS
        .iter()
        .map(|&(film, look)| variation_name(film, look))
        .collect();
    let variation = combo(
        ID_VARIATION,
        y,
        &variation_items,
        variation_index(settings.film, settings.look),
    );
    y += ROW;
    label("Effects", y);
    let effects = child(
        "BUTTON",
        "On",
        BS_AUTOCHECKBOX as WINDOW_STYLE | WS_TABSTOP,
        ID_EFFECTS,
        control_x,
        y + 6,
        56,
        20,
    );
    // SAFETY: a live checkbox.
    unsafe { SendMessageW(effects, BM_SETCHECK, usize::from(settings.effects), 0) };
    let frequency_items: Vec<String> = FREQUENCIES.iter().map(|f| f.name().to_string()).collect();
    let frequency = child(
        "COMBOBOX",
        "",
        CBS_DROPDOWNLIST as WINDOW_STYLE | WS_VSCROLL | WS_TABSTOP,
        ID_FREQUENCY,
        control_x + 64,
        y,
        control_w - 64,
        ROW * 4,
    );
    for item in &frequency_items {
        let item = wide(item);
        // SAFETY: a live combo box and a NUL-terminated string.
        unsafe { SendMessageW(frequency, CB_ADDSTRING, 0, item.as_ptr() as LPARAM) };
    }
    let frequency_selected = FREQUENCIES
        .iter()
        .position(|&f| f == settings.effect_frequency)
        .unwrap_or(1);
    // SAFETY: a live combo box.
    unsafe { SendMessageW(frequency, CB_SETCURSEL, frequency_selected, 0) };
    y += ROW;
    label("3D effects", y);
    let effects_3d = child(
        "BUTTON",
        "On",
        BS_AUTOCHECKBOX as WINDOW_STYLE | WS_TABSTOP,
        ID_EFFECTS_3D,
        control_x,
        y + 6,
        56,
        20,
    );
    // SAFETY: a live checkbox.
    unsafe { SendMessageW(effects_3d, BM_SETCHECK, usize::from(settings.effects_3d), 0) };
    y += ROW;
    label("Frame rate", y);
    let smoothness_items: Vec<String> = SMOOTHNESSES.iter().map(|s| s.name().to_string()).collect();
    let smoothness = combo(
        ID_SMOOTHNESS,
        y,
        &smoothness_items,
        SMOOTHNESSES
            .iter()
            .position(|&s| s == settings.smoothness)
            .unwrap_or(2),
    );
    y += ROW;
    label("Speed", y);
    let speed_items: Vec<String> = SPEEDS.iter().map(|s| s.name().to_string()).collect();
    let speed = combo(
        ID_SPEED,
        y,
        &speed_items,
        SPEEDS
            .iter()
            .position(|&s| s == settings.speed)
            .unwrap_or(0),
    );
    y += ROW;
    label("Screens", y);
    // One checkbox per screen, left to right, the primary marked; four
    // to a row, each after the last by its own width: a box's click area
    // is its whole width, so "1 (main)" at a fixed spacing covered box 2
    // and took its clicks.
    let mut next_x = control_x;
    let screens: Vec<HWND> = all
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let title = if m.primary {
                format!("{} (main)", i + 1)
            } else {
                (i + 1).to_string()
            };
            let (col, row) = (i % 4, i / 4);
            if col == 0 {
                next_x = control_x;
            }
            let width = if m.primary { 90 } else { 46 };
            let c = child(
                "BUTTON",
                &title,
                BS_AUTOCHECKBOX as WINDOW_STYLE | WS_TABSTOP,
                ID_SCREEN + i as u16,
                next_x,
                y + 6 + row as i32 * 22,
                width,
                20,
            );
            next_x += width + 6;
            // SAFETY: a live checkbox.
            unsafe { SendMessageW(c, BM_SETCHECK, usize::from(settings.monitor_on(i)), 0) };
            c
        })
        .collect();
    y += ROW + 22 * screen_rows;
    let button_w = 90;
    // Left of the buttons, small: what this is, and what it is not.
    let note = child(
        "STATIC",
        "Unofficial fan project built on open source. Not affiliated with the films or their studios.",
        SS_LEFT,
        0,
        MARGIN,
        y + 2,
        WIDTH - MARGIN - 2 * button_w - 8 - MARGIN - 8,
        48,
    );
    // SAFETY: a live child and a font that outlives the window.
    unsafe { SendMessageW(note, WM_SETFONT, fine as usize, 1) };
    child(
        "BUTTON",
        "Save",
        BS_DEFPUSHBUTTON as WINDOW_STYLE | WS_TABSTOP,
        IDOK as u16,
        WIDTH - MARGIN - 2 * button_w - 8,
        y + 6,
        button_w,
        28,
    );
    child(
        "BUTTON",
        "Cancel",
        BS_PUSHBUTTON as WINDOW_STYLE | WS_TABSTOP,
        IDCANCEL as u16,
        WIDTH - MARGIN - button_w,
        y + 6,
        button_w,
        28,
    );
    y += 44;
    let link = child(
        "STATIC",
        "Support this project on Patreon",
        SS_RIGHT | SS_NOTIFY,
        ID_LINK,
        WIDTH - MARGIN - 220,
        y + 2,
        220,
        18,
    );
    // SAFETY: a live child and a font that outlives the window.
    unsafe { SendMessageW(link, WM_SETFONT, small as usize, 1) };

    // SAFETY: a stock cursor.
    let hand = unsafe { LoadCursorW(std::ptr::null_mut(), IDC_HAND) };
    let dialog = Box::new(Dialog {
        variation,
        effects,
        frequency,
        smoothness,
        speed,
        effects_3d,
        screens,
        link,
        fonts: vec![normal, bold, small, fine],
        hand,
        settings,
        saved: std::cell::Cell::new(false),
    });
    let dialog = Box::into_raw(dialog);
    // SAFETY: the pointer stays valid until after the message loop, when
    // it is turned back into a box below.
    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, dialog as isize);
        (*dialog).update_effects();
        ShowWindow(hwnd, SW_SHOWNORMAL);
        SetForegroundWindow(hwnd);
    }
    // SAFETY: a live window.
    let window_dpi = unsafe { GetDpiForWindow(hwnd) };
    tracing::info!(dpi, window_dpi, parent = ?parent, "settings dialog open");

    // SAFETY: `MSG` is plain data for which all zeroes is valid.
    let mut msg: MSG = unsafe { std::mem::zeroed() };
    // SAFETY: the classic message loop; `msg` is a valid out-pointer and
    // the loop ends when `WM_DESTROY` posts the quit message.
    unsafe {
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            if IsDialogMessageW(hwnd, &msg) == 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
    // SAFETY: the window's pointer to the state is cleared first (harmless
    // on a destroyed window; one still alive, if the loop ended another way,
    // then finds 0), so nothing dereferences it once it is freed; the
    // pointer came from `Box::into_raw` above.
    let dialog = unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        Box::from_raw(dialog)
    };
    for font in &dialog.fonts {
        // SAFETY: fonts created above and no longer selected anywhere.
        unsafe { DeleteObject(*font) };
    }
    Ok(dialog.saved.get())
}
