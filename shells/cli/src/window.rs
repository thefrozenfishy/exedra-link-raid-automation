//! The PC game window: capture with PrintWindow, clicks and wheel with SendInput.
//! Same approach as the Python bot (pywin32 + pydirectinput), so it behaves the same.

use lra_kernel::vision::Frame;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    ClientToScreen, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits, GetDeviceCaps,
    GetWindowDC, ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HGDIOBJ, LOGPIXELSX,
};
use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP,
    MOUSEEVENTF_MOVE, MOUSEEVENTF_WHEEL, MOUSEINPUT, VIRTUAL_KEY, VK_CONTROL, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GetClientRect, GetCursorPos, GetForegroundWindow, GetSystemMetrics, GetWindowRect, IsIconic, IsWindow,
    SetCursorPos, SetForegroundWindow, SetProcessDPIAware, GetAncestor, WindowFromPoint, GA_ROOT, PW_RENDERFULLCONTENT, SM_CXSCREEN, SM_CYSCREEN,
};

/// Physical pixels everywhere (pyautogui does the same on import).
pub fn make_dpi_aware() {
    unsafe {
        let _ = SetProcessDPIAware();
    }
}

/// Display scale (1.0, 1.25, 1.5 ...), v1 `get_dpi_scale`.
pub fn dpi_scale() -> f32 {
    unsafe {
        let hdc = GetDC(HWND::default());
        let dpi = GetDeviceCaps(hdc, LOGPIXELSX);
        ReleaseDC(HWND::default(), hdc);
        if dpi > 0 {
            dpi as f32 / 96.0
        } else {
            1.0
        }
    }
}

/// True while Ctrl+Shift+<key> is held (polled; no hook or message loop needed).
pub fn hotkey_down(key: char) -> bool {
    let down = |vk: u16| unsafe { GetAsyncKeyState(vk as i32) as u16 & 0x8000 != 0 };
    down(VK_CONTROL.0) && down(VK_SHIFT.0) && down(VIRTUAL_KEY(key.to_ascii_uppercase() as u16).0)
}

pub struct GameWindow {
    hwnd: HWND,
    title: String,
    dpi_scale: f32,
}

impl GameWindow {
    pub fn find(title: &str) -> Result<Self, String> {
        let wide: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
        let hwnd = unsafe { FindWindowW(PCWSTR::null(), PCWSTR(wide.as_ptr())) }
            .map_err(|_| format!("Game window \"{title}\" not found. Start the game (or set exe_name in the settings)."))?;
        if hwnd.0.is_null() {
            return Err(format!("Game window \"{title}\" not found."));
        }
        Ok(GameWindow { hwnd, title: title.to_string(), dpi_scale: dpi_scale() })
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    fn alive(&self) -> Result<(), String> {
        if unsafe { IsWindow(self.hwnd) }.as_bool() {
            Ok(())
        } else {
            Err("the game window was closed".into())
        }
    }

    /// Client-area origin on screen and size, in physical pixels.
    pub fn client_rect(&self) -> Result<(i32, i32, u32, u32), String> {
        self.alive()?;
        let mut rc = RECT::default();
        unsafe { GetClientRect(self.hwnd, &mut rc) }.map_err(|e| e.to_string())?;
        let mut p = POINT { x: 0, y: 0 };
        unsafe {
            let _ = ClientToScreen(self.hwnd, &mut p);
        }
        Ok((p.x, p.y, (rc.right - rc.left).max(0) as u32, (rc.bottom - rc.top).max(0) as u32))
    }

    /// v1 `_capture_client`: PrintWindow(PW_RENDERFULLCONTENT) of the whole window, cropped to the
    /// client area. Works even when the window is partly covered.
    pub fn capture(&self) -> Result<Frame, String> {
        self.alive()?;
        if unsafe { IsIconic(self.hwnd) }.as_bool() {
            return Err("the game window is minimised".into());
        }
        let mut wr = RECT::default();
        unsafe { GetWindowRect(self.hwnd, &mut wr) }.map_err(|e| e.to_string())?;
        let (w, h) = (wr.right - wr.left, wr.bottom - wr.top);
        if w <= 0 || h <= 0 {
            return Err("game window has no size".into());
        }
        let mut bgra = vec![0u8; (w * h * 4) as usize];
        unsafe {
            let wdc = GetWindowDC(self.hwnd);
            let mdc = CreateCompatibleDC(wdc);
            let bmp = CreateCompatibleBitmap(wdc, w, h);
            let old = SelectObject(mdc, HGDIOBJ(bmp.0));
            let _ = PrintWindow(self.hwnd, mdc, PRINT_WINDOW_FLAGS(PW_RENDERFULLCONTENT));
            let mut bi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h, // top-down rows
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            SelectObject(mdc, old);
            let lines = GetDIBits(mdc, bmp, 0, h as u32, Some(bgra.as_mut_ptr() as *mut _), &mut bi, DIB_RGB_COLORS);
            let _ = DeleteObject(HGDIOBJ(bmp.0));
            let _ = DeleteDC(mdc);
            ReleaseDC(self.hwnd, wdc);
            if lines == 0 {
                return Err("GetDIBits failed".into());
            }
        }
        // crop to the client area
        let (cx, cy, cw, ch) = self.client_rect()?;
        let (ox, oy) = ((cx - wr.left).max(0) as u32, (cy - wr.top).max(0) as u32);
        let (cw, ch) = (cw.min(w as u32 - ox), ch.min(h as u32 - oy));
        let mut rgba = Vec::with_capacity((cw * ch * 4) as usize);
        for y in oy..oy + ch {
            let row = ((y * w as u32 + ox) * 4) as usize;
            for px in bgra[row..row + (cw * 4) as usize].chunks_exact(4) {
                rgba.extend_from_slice(&[px[2], px[1], px[0], 255]);
            }
        }
        Ok(Frame::new(cw, ch, rgba))
    }

    /// v1 `move_cursor_off_game` (before every capture): if the mouse is over the game and the
    /// game is the top window there, put it on the game's bottom-right corner pixel so no hover
    /// highlight ends up in what is read.
    pub fn park_if_over(&self) {
        let Ok((cx, cy, cw, ch)) = self.client_rect() else { return };
        unsafe {
            let mut cur = POINT::default();
            if GetCursorPos(&mut cur).is_err() {
                return;
            }
            let (right, bottom) = (cx + cw as i32, cy + ch as i32);
            if !(cx <= cur.x && cur.x < right && cy <= cur.y && cur.y < bottom) {
                return;
            }
            let under = WindowFromPoint(cur);
            if GetAncestor(under, GA_ROOT) != self.hwnd {
                return;
            }
            let corner = (right - 2, bottom - 2);
            if (cur.x, cur.y) == corner {
                return;
            }
            let _ = SetCursorPos(corner.0, corner.1);
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    /// Bring the game to the front, run `f` with screen coordinates of client (x, y), then move
    /// the pointer off the game and put the cursor and the previously focused window back
    /// (v1 `click`, plus the move-off).
    fn with_focus(&self, x: f32, y: f32, f: impl FnOnce(i32, i32)) -> Result<(), String> {
        let (cx, cy, cw, ch) = self.client_rect()?;
        unsafe {
            let prev = GetForegroundWindow();
            let _ = SetForegroundWindow(self.hwnd);
            std::thread::sleep(std::time::Duration::from_millis(20));
            let mut cur = POINT::default();
            let _ = GetCursorPos(&mut cur);
            f(cx + x.round() as i32, cy + y.round() as i32);
            // A real move event off the game: SetCursorPos alone doesn't tell the game the pointer
            // left, so it kept hovering the last clicked element, which can change what we read.
            let (px, py) = park_point(cx, cy, cw as i32, ch as i32);
            Self::move_abs(px, py);
            std::thread::sleep(std::time::Duration::from_millis(20));
            // back to where the user had it, unless that is on the game (then it stays parked)
            let inside = cur.x >= cx && cur.x < cx + cw as i32 && cur.y >= cy && cur.y < cy + ch as i32;
            if !inside {
                let _ = SetCursorPos(cur.x, cur.y);
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
            if !prev.0.is_null() && IsWindow(prev).as_bool() {
                let _ = SetForegroundWindow(prev);
            }
        }
        Ok(())
    }

    fn send(mi: MOUSEINPUT) {
        let input = INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi } };
        unsafe {
            SendInput(&[input], std::mem::size_of::<INPUT>() as i32);
        }
    }

    fn mouse(flags: windows::Win32::UI::Input::KeyboardAndMouse::MOUSE_EVENT_FLAGS, data: i32) {
        Self::send(MOUSEINPUT { dx: 0, dy: 0, mouseData: data as u32, dwFlags: flags, time: 0, dwExtraInfo: 0 });
    }

    /// pydirectinput.moveTo: an absolute MOVE input event (not SetCursorPos). The game only
    /// updates what is under the pointer from move events, so a click without one misses.
    /// Same coordinate formula as pydirectinput (primary screen, +1).
    fn move_abs(sx: i32, sy: i32) {
        let (w, h) = unsafe { (GetSystemMetrics(SM_CXSCREEN).max(1), GetSystemMetrics(SM_CYSCREEN).max(1)) };
        let nx = sx * 65536 / w + 1;
        let ny = sy * 65536 / h + 1;
        Self::send(MOUSEINPUT { dx: nx, dy: ny, mouseData: 0, dwFlags: MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE, time: 0, dwExtraInfo: 0 });
    }

    /// pydirectinput.click: move, pause 0.1 s, one input event with LEFTDOWN|LEFTUP, pause 0.1 s.
    fn pdi_click(sx: i32, sy: i32) {
        let pause = std::time::Duration::from_millis(100);
        Self::move_abs(sx, sy);
        std::thread::sleep(pause);
        Self::mouse(MOUSEEVENTF_LEFTDOWN | MOUSEEVENTF_LEFTUP, 0);
        std::thread::sleep(pause);
    }

    /// Left click at client (x, y).
    pub fn click(&self, x: f32, y: f32) -> Result<(), String> {
        self.with_focus(x, y, Self::pdi_click)
    }

    /// v1 `click(x, y, pyautogui.RIGHT)`: the game takes a right click as "back".
    pub fn right_click(&self, x: f32, y: f32) -> Result<(), String> {
        self.with_focus(x, y, |sx, sy| {
            let pause = std::time::Duration::from_millis(100);
            Self::move_abs(sx, sy);
            std::thread::sleep(pause);
            Self::mouse(MOUSEEVENTF_RIGHTDOWN | MOUSEEVENTF_RIGHTUP, 0);
            std::thread::sleep(pause);
        })
    }

    /// v1 `scroll`: point at (x, y), then `clicks` wheel notches; positive = wheel down.
    /// v1 used a delta of -120 / DPI scale per notch; kept for identical scroll distances.
    /// `click_first`: v1 clicked at (x, y) before the wheel; the link raid lists keep that. The
    /// crys reader's Stock grid is wall-to-wall crys, so there that click selected one (an "In Use"
    /// one pops up "Currently set to another slot." and the grid never paged: PC video
    /// 2026-12-01); with_focus already brings the game to the front, so it only moves there.
    pub fn scroll(&self, x: f32, y: f32, clicks: i32, notch_pause_ms: u64, click_first: bool) -> Result<(), String> {
        let delta = (-120.0 / self.dpi_scale) as i32 * clicks.signum();
        self.with_focus(x, y, |sx, sy| {
            if click_first {
                Self::pdi_click(sx, sy);
            } else {
                Self::move_abs(sx, sy);
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            for _ in 0..clicks.abs() {
                Self::mouse(MOUSEEVENTF_WHEEL, delta);
                std::thread::sleep(std::time::Duration::from_millis(notch_pause_ms));
            }
        })
    }
}

/// A spot just outside the game's client area on the primary screen (right, left, below, above);
/// when the game covers the whole screen, its bottom-right corner pixel.
fn park_point(cx: i32, cy: i32, cw: i32, ch: i32) -> (i32, i32) {
    let (sw, sh) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
    let gap = 12;
    let mid_y = (cy + ch / 2).clamp(0, sh - 1);
    let mid_x = (cx + cw / 2).clamp(0, sw - 1);
    if cx + cw + gap < sw {
        (cx + cw + gap, mid_y)
    } else if cx - gap >= 0 {
        (cx - gap, mid_y)
    } else if cy + ch + gap < sh {
        (mid_x, cy + ch + gap)
    } else if cy - gap >= 0 {
        (mid_x, cy - gap)
    } else {
        (sw - 1, sh - 1)
    }
}
