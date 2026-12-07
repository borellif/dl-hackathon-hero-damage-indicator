//! Compact zero-terminal native Windows status window and cross-platform status sink.
//!
//! On Windows (unless `--headless` is set), renders a lightweight native Win32 status
//! window showing live helper state, the `127.0.0.1:<port>` bridge indicator, active
//! match/replay details, and a clean-shutdown close button. On non-Windows platforms
//! (Linux/WSL), [`StatusSink`] acts as a lightweight state holder with no GUI dependency.

#[cfg(windows)]
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::AtomicIsize;
#[cfg(windows)]
use std::sync::atomic::{AtomicBool, Ordering};

use hdi_helper::orchestrator::StatusSnapshot;

/// Thread-safe handle shared between the helper sync loop and the status window.
pub struct StatusSink {
    snapshot: Mutex<StatusSnapshot>,
    #[cfg_attr(not(windows), allow(dead_code))]
    hwnd: AtomicIsize,
}

impl StatusSink {
    /// Creates a new [`StatusSink`] initialized with `initial`.
    #[must_use]
    pub fn new(initial: StatusSnapshot) -> Self {
        Self {
            snapshot: Mutex::new(initial),
            hwnd: AtomicIsize::new(0),
        }
    }

    /// Updates the displayed [`StatusSnapshot`] and requests an immediate window repaint.
    pub fn update(&self, next: StatusSnapshot) {
        let mut guard = self
            .snapshot
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *guard = next;
        drop(guard);

        #[cfg(windows)]
        {
            let hwnd = self.hwnd.load(Ordering::Acquire);
            if hwnd != 0 {
                // SAFETY: `PostMessageW` is thread-safe and Win32 safely rejects an invalid or
                // concurrently destroyed `HWND` with a zero return value (no UB on TOCTOU race).
                unsafe {
                    windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(
                        hwnd,
                        win32::WM_APP_STATUS_UPDATED,
                        0,
                        0,
                    );
                }
            }
        }
    }

    /// Returns a cloned copy of the latest [`StatusSnapshot`].
    #[cfg_attr(not(windows), allow(dead_code))]
    #[must_use]
    pub fn snapshot(&self) -> StatusSnapshot {
        self.snapshot
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    #[cfg(windows)]
    fn set_hwnd(&self, hwnd: isize) {
        self.hwnd.store(hwnd, Ordering::Release);
    }
}

/// On Windows release builds compiled with `windows_subsystem = "windows"`, attaches to
/// the parent terminal when `--headless` or `--help` is passed so CLI output remains visible.
pub fn attach_parent_console_if_needed() {
    #[cfg(windows)]
    {
        // SAFETY: Win32 `AttachConsole(ATTACH_PARENT_PROCESS)` is safe to call at startup;
        // if no parent console exists (e.g., Explorer double-click), it harmlessly returns 0.
        unsafe {
            windows_sys::Win32::System::Console::AttachConsole(
                windows_sys::Win32::System::Console::ATTACH_PARENT_PROCESS,
            );
        }
    }
}

/// Opens and runs the compact native Windows status window until the user closes it.
///
/// Closing the window sets `stop_flag` so the background helper thread detaches any
/// active `MatchSource`, shuts down `BridgeServer`, and exits cleanly with code `0`.
#[cfg(windows)]
pub fn run_status_window(sink: Arc<StatusSink>, stop_flag: Arc<AtomicBool>) -> Result<(), String> {
    win32::run(sink, stop_flag)
}

#[cfg(windows)]
mod win32 {
    use std::ptr;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use hdi_helper::orchestrator::StatusTone;
    use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::{
        BeginPaint, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateFontW, CreatePen,
        CreateSolidBrush, DEFAULT_CHARSET, DEFAULT_PITCH, DT_END_ELLIPSIS, DT_LEFT, DT_SINGLELINE,
        DT_WORDBREAK, DeleteObject, DrawTextW, Ellipse, EndPaint, FF_DONTCARE, FW_BOLD, FW_NORMAL,
        FW_SEMIBOLD, FillRect, HDC, HFONT, InvalidateRect, LineTo, MoveToEx, OUT_DEFAULT_PRECIS,
        PAINTSTRUCT, PS_SOLID, SelectObject, SetBkMode, SetTextColor, TRANSPARENT, UpdateWindow,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
        GWLP_USERDATA, GetClientRect, GetMessageW, GetSystemMetrics, GetWindowLongPtrW, IDC_ARROW,
        KillTimer, LoadCursorW, MSG, PostQuitMessage, RegisterClassW, SM_CXSCREEN, SM_CYSCREEN,
        SW_SHOW, SetTimer, SetWindowLongPtrW, ShowWindow, TranslateMessage, WM_APP, WM_CLOSE,
        WM_DESTROY, WM_ERASEBKGND, WM_PAINT, WM_TIMER, WNDCLASSW, WS_CAPTION, WS_MINIMIZEBOX,
        WS_OVERLAPPED, WS_SYSMENU,
    };

    use super::StatusSink;

    pub(super) const WM_APP_STATUS_UPDATED: u32 = WM_APP + 1;
    const REFRESH_TIMER_ID: usize = 1;
    const REFRESH_TIMER_MS: u32 = 250;

    const WINDOW_WIDTH: i32 = 460;
    const WINDOW_HEIGHT: i32 = 240;

    const fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
        (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
    }

    const COLOR_BG: COLORREF = rgb(20, 22, 28);
    const COLOR_DIVIDER: COLORREF = rgb(44, 49, 60);
    const COLOR_TEXT_PRIMARY: COLORREF = rgb(242, 245, 250);
    const COLOR_TEXT_SECONDARY: COLORREF = rgb(168, 177, 194);
    const COLOR_TEXT_MUTED: COLORREF = rgb(124, 134, 152);
    const COLOR_BADGE_BG: COLORREF = rgb(34, 39, 50);
    const COLOR_BADGE_TEXT: COLORREF = rgb(186, 200, 224);

    const COLOR_TONE_PENDING: COLORREF = rgb(245, 179, 66);
    const COLOR_TONE_ACTIVE: COLORREF = rgb(52, 211, 153);
    const COLOR_TONE_ERROR: COLORREF = rgb(244, 63, 94);

    struct UiFonts {
        title: HFONT,
        badge: HFONT,
        headline: HFONT,
        body: HFONT,
        footer: HFONT,
    }

    impl UiFonts {
        fn new() -> Self {
            Self {
                title: create_ui_font(-15, FW_SEMIBOLD),
                badge: create_ui_font(-12, FW_SEMIBOLD),
                headline: create_ui_font(-18, FW_BOLD),
                body: create_ui_font(-14, FW_NORMAL),
                footer: create_ui_font(-12, FW_NORMAL),
            }
        }
    }

    impl Drop for UiFonts {
        fn drop(&mut self) {
            for font in [
                self.title,
                self.badge,
                self.headline,
                self.body,
                self.footer,
            ] {
                if font != 0 {
                    unsafe { DeleteObject(font) };
                }
            }
        }
    }

    struct WindowContext {
        sink: Arc<StatusSink>,
        stop_flag: Arc<AtomicBool>,
        fonts: UiFonts,
    }

    fn to_wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn create_ui_font(height: i32, weight: u32) -> HFONT {
        let face = to_wide("Segoe UI");
        // SAFETY: Null-terminated UTF-16 font face name passed to GDI `CreateFontW`.
        unsafe {
            CreateFontW(
                height,
                0,
                0,
                0,
                weight as i32,
                0,
                0,
                0,
                u32::from(DEFAULT_CHARSET),
                u32::from(OUT_DEFAULT_PRECIS),
                u32::from(CLIP_DEFAULT_PRECIS),
                u32::from(CLEARTYPE_QUALITY),
                u32::from(DEFAULT_PITCH | FF_DONTCARE),
                face.as_ptr(),
            )
        }
    }

    unsafe fn draw_text_line(
        hdc: HDC,
        font: HFONT,
        color: COLORREF,
        text: &str,
        mut rect: RECT,
        flags: u32,
    ) {
        let prev_font = unsafe { SelectObject(hdc, font) };
        unsafe { SetTextColor(hdc, color) };
        let wide = to_wide(text);
        unsafe {
            DrawTextW(
                hdc,
                wide.as_ptr(),
                (wide.len().saturating_sub(1)) as i32,
                &mut rect,
                flags,
            );
            SelectObject(hdc, prev_font);
        }
    }

    unsafe fn paint_window(hwnd: HWND, ctx: &WindowContext) {
        let mut ps: PAINTSTRUCT = unsafe { std::mem::zeroed() };
        let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
        if hdc == 0 {
            return;
        }

        let mut client = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        unsafe { GetClientRect(hwnd, &mut client) };

        let bg_brush = unsafe { CreateSolidBrush(COLOR_BG) };
        unsafe { FillRect(hdc, &client, bg_brush) };
        unsafe { DeleteObject(bg_brush) };
        unsafe { SetBkMode(hdc, TRANSPARENT as i32) };

        let snap = ctx.sink.snapshot();
        let fonts = &ctx.fonts;

        let pad_x = 20;
        let right = client.right - pad_x;

        // Top row: App title + mode badge.
        let header_title = format!(
            "Deadlock Hero Damage Indicator  v{}",
            env!("CARGO_PKG_VERSION")
        );
        unsafe {
            draw_text_line(
                hdc,
                fonts.title,
                COLOR_TEXT_SECONDARY,
                &header_title,
                RECT {
                    left: pad_x,
                    top: 16,
                    right: right - 115,
                    bottom: 38,
                },
                DT_LEFT | DT_SINGLELINE | DT_END_ELLIPSIS,
            );
        }

        let badge_rect = RECT {
            left: right - 108,
            top: 14,
            right,
            bottom: 36,
        };
        let badge_brush = unsafe { CreateSolidBrush(COLOR_BADGE_BG) };
        unsafe { FillRect(hdc, &badge_rect, badge_brush) };
        unsafe { DeleteObject(badge_brush) };
        unsafe {
            draw_text_line(
                hdc,
                fonts.badge,
                COLOR_BADGE_TEXT,
                &snap.mode_label,
                RECT {
                    left: badge_rect.left + 8,
                    top: badge_rect.top + 3,
                    right: badge_rect.right - 6,
                    bottom: badge_rect.bottom - 2,
                },
                DT_LEFT | DT_SINGLELINE | DT_END_ELLIPSIS,
            );
        }

        // Status indicator dot + primary headline.
        let dot_color = match snap.status.tone() {
            StatusTone::Pending => COLOR_TONE_PENDING,
            StatusTone::Active => COLOR_TONE_ACTIVE,
            StatusTone::Error => COLOR_TONE_ERROR,
        };
        let dot_brush = unsafe { CreateSolidBrush(dot_color) };
        let dot_pen = unsafe { CreatePen(PS_SOLID, 1, dot_color) };
        let prev_brush = unsafe { SelectObject(hdc, dot_brush) };
        let prev_pen = unsafe { SelectObject(hdc, dot_pen) };
        unsafe {
            Ellipse(hdc, pad_x, 58, pad_x + 12, 70);
            SelectObject(hdc, prev_brush);
            SelectObject(hdc, prev_pen);
            DeleteObject(dot_brush);
            DeleteObject(dot_pen);
        }

        let headline = snap.status.headline();
        let detail = snap.status.detail();
        let headline_bottom = if detail.is_some() { 92 } else { 114 };
        unsafe {
            draw_text_line(
                hdc,
                fonts.headline,
                COLOR_TEXT_PRIMARY,
                &headline,
                RECT {
                    left: pad_x + 20,
                    top: 52,
                    right,
                    bottom: headline_bottom,
                },
                DT_LEFT | DT_WORDBREAK,
            );
        }

        // Optional secondary detail line (match ID / replay filename / guidance).
        if let Some(detail) = detail {
            unsafe {
                draw_text_line(
                    hdc,
                    fonts.body,
                    COLOR_TEXT_SECONDARY,
                    &detail,
                    RECT {
                        left: pad_x + 20,
                        top: 86,
                        right,
                        bottom: 112,
                    },
                    DT_LEFT | DT_SINGLELINE | DT_END_ELLIPSIS,
                );
            }
        }

        // Subtle horizontal divider.
        let divider_pen = unsafe { CreatePen(PS_SOLID, 1, COLOR_DIVIDER) };
        let prev_div_pen = unsafe { SelectObject(hdc, divider_pen) };
        unsafe {
            MoveToEx(hdc, pad_x, 120, ptr::null_mut());
            LineTo(hdc, right, 120);
            SelectObject(hdc, prev_div_pen);
            DeleteObject(divider_pen);
        }

        // Bridge indicator line + shutdown hint.
        let bridge_line = snap.bridge_line();
        let bridge_color = if snap.bridge_active {
            COLOR_TEXT_PRIMARY
        } else {
            COLOR_TONE_ERROR
        };
        unsafe {
            draw_text_line(
                hdc,
                fonts.body,
                bridge_color,
                &bridge_line,
                RECT {
                    left: pad_x,
                    top: 132,
                    right,
                    bottom: 154,
                },
                DT_LEFT | DT_SINGLELINE | DT_END_ELLIPSIS,
            );
            draw_text_line(
                hdc,
                fonts.footer,
                COLOR_TEXT_MUTED,
                "Spectator-only • Close this window to stop",
                RECT {
                    left: pad_x,
                    top: 158,
                    right,
                    bottom: 178,
                },
                DT_LEFT | DT_SINGLELINE | DT_END_ELLIPSIS,
            );
            EndPaint(hwnd, &ps);
        }
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        let ctx_ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const WindowContext };

        match msg {
            WM_ERASEBKGND => 1,
            WM_PAINT => {
                if !ctx_ptr.is_null() {
                    let ctx = unsafe { &*ctx_ptr };
                    unsafe { paint_window(hwnd, ctx) };
                    0
                } else {
                    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
                }
            }
            WM_APP_STATUS_UPDATED => {
                if !ctx_ptr.is_null() {
                    let ctx = unsafe { &*ctx_ptr };
                    if ctx.stop_flag.load(Ordering::Acquire) {
                        unsafe { DestroyWindow(hwnd) };
                        return 0;
                    }
                }
                unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
                0
            }
            WM_TIMER => {
                if !ctx_ptr.is_null() {
                    let ctx = unsafe { &*ctx_ptr };
                    if ctx.stop_flag.load(Ordering::Acquire) {
                        unsafe { DestroyWindow(hwnd) };
                    }
                }
                0
            }
            WM_CLOSE => {
                if !ctx_ptr.is_null() {
                    let ctx = unsafe { &*ctx_ptr };
                    ctx.stop_flag.store(true, Ordering::Release);
                }
                unsafe { DestroyWindow(hwnd) };
                0
            }
            WM_DESTROY => {
                unsafe { KillTimer(hwnd, REFRESH_TIMER_ID) };
                if !ctx_ptr.is_null() {
                    let ctx = unsafe { &*ctx_ptr };
                    ctx.sink.set_hwnd(0);
                    ctx.stop_flag.store(true, Ordering::Release);
                }
                unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) };
                unsafe { PostQuitMessage(0) };
                0
            }
            _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
        }
    }

    pub(super) fn run(sink: Arc<StatusSink>, stop_flag: Arc<AtomicBool>) -> Result<(), String> {
        let hinstance = unsafe { GetModuleHandleW(ptr::null()) };
        let class_name = to_wide("HdiHelperStatusWindow");
        let window_title = format!(
            "Deadlock Hero Damage Indicator — v{} ({})",
            env!("CARGO_PKG_VERSION"),
            env!("HDI_BUILD_ID")
        );
        let title = to_wide(&window_title);

        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: 0,
            hCursor: unsafe { LoadCursorW(0, IDC_ARROW) },
            hbrBackground: 0,
            lpszMenuName: ptr::null(),
            lpszClassName: class_name.as_ptr(),
        };

        let atom = unsafe { RegisterClassW(&wc) };
        if atom == 0 {
            return Err("failed to register Win32 status window class".to_string());
        }

        let screen_w = unsafe { GetSystemMetrics(SM_CXSCREEN) };
        let screen_h = unsafe { GetSystemMetrics(SM_CYSCREEN) };
        let pos_x = ((screen_w - WINDOW_WIDTH) / 2).max(40);
        let pos_y = ((screen_h - WINDOW_HEIGHT) / 2).max(40);

        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                class_name.as_ptr(),
                title.as_ptr(),
                style,
                pos_x,
                pos_y,
                WINDOW_WIDTH,
                WINDOW_HEIGHT,
                0,
                0,
                hinstance,
                ptr::null(),
            )
        };
        if hwnd == 0 {
            return Err("failed to create Win32 status window".to_string());
        }

        let ctx = Box::new(WindowContext {
            sink: Arc::clone(&sink),
            stop_flag: Arc::clone(&stop_flag),
            fonts: UiFonts::new(),
        });
        let ctx_ptr = Box::into_raw(ctx);
        unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, ctx_ptr as isize) };
        sink.set_hwnd(hwnd);

        unsafe {
            SetTimer(hwnd, REFRESH_TIMER_ID, REFRESH_TIMER_MS, None);
            ShowWindow(hwnd, SW_SHOW);
            UpdateWindow(hwnd);
        }

        let mut msg: MSG = unsafe { std::mem::zeroed() };
        loop {
            let ret = unsafe { GetMessageW(&mut msg, 0, 0, 0) };
            if ret > 0 {
                unsafe {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            } else {
                if ret < 0 {
                    // Abnormal GetMessageW failure: ensure the window is torn down before dropping ctx.
                    unsafe { DestroyWindow(hwnd) };
                }
                break;
            }
        }

        // Clean up context after window destruction completes.
        sink.set_hwnd(0);
        drop(unsafe { Box::from_raw(ctx_ptr) });
        stop_flag.store(true, Ordering::Release);
        Ok(())
    }
}
