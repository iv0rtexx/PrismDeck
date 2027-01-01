//! Native Win32 visual window + invisible alpha `1/255` hit-test window pair.
//! Gives true per-pixel OS click-through, zero `WS_EX_LAYERED` flicker on the visual surface,
//! and complete decoupling from `eframe`'s bottom dock window (`Alt+G` never touches the Notch!).

use std::ffi::c_void;
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, POINT, RECT, SIZE};
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

#[allow(dead_code)]
pub const NOTCH_VISUAL_TITLE: &str = "PrismDeck Notch";
#[allow(dead_code)]
pub const NOTCH_HIT_TITLE: &str = "PrismDeck Notch Hit";

/// Holds the invisible layered hit-test window's DIB so only the active rounded notch/menu
/// region receives alpha `1/255` (clickable/hoverable), while `0` passes straight through!
pub struct HitMask {
    pub hwnd: HWND,
    mem_dc: HDC,
    dib: HBITMAP,
    old_bmp: HGDIOBJ,
    bits: *mut u8,
    w_px: i32,
    h_px: i32,
    last_key: (i32, i32, i32, i32, i32, i32, i32, i32, i32),
}

impl Drop for HitMask {
    fn drop(&mut self) {
        unsafe {
            if !self.mem_dc.is_invalid() {
                if !self.old_bmp.is_invalid() {
                    let _ = SelectObject(self.mem_dc, self.old_bmp);
                }
                if !self.dib.is_invalid() {
                    let _ = DeleteObject(self.dib);
                }
                let _ = DeleteDC(self.mem_dc);
            }
            if !self.hwnd.is_invalid() && self.hwnd.0 as isize != 0 {
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}

impl HitMask {
    pub fn new(hwnd: HWND, w_px: i32, h_px: i32) -> Option<Self> {
        unsafe {
            let screen = GetDC(HWND::default());
            let mem_dc = CreateCompatibleDC(screen);
            let _ = ReleaseDC(HWND::default(), screen);
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w_px,
                    biHeight: -h_px, // top-down
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut ptr: *mut c_void = std::ptr::null_mut();
            let dib = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut ptr, None, 0).ok()?;
            let old_bmp = SelectObject(mem_dc, dib);
            Some(Self {
                hwnd,
                mem_dc,
                dib,
                old_bmp,
                bits: ptr as *mut u8,
                w_px,
                h_px,
                last_key: (-1, -1, -1, -1, -1, -1, -1, -1, -1),
            })
        }
    }

    /// Updates the hit-test bitmap ONLY when the notch or popup menu rect changes by >= 1 px.
    /// Pixels inside `primary` or `secondary` get alpha `1/255` (invisible, clickable); all else `0`.
    pub fn update(
        &mut self,
        x_px: i32,
        y_px: i32,
        primary: (i32, i32, i32, i32), // x0, y0, x1, y1 in window px
        secondary: Option<(i32, i32, i32, i32)>,
        visible: bool,
    ) {
        let key = if !visible {
            (0, 0, 0, 0, 0, 0, 0, 0, 0)
        } else {
            let s = secondary.unwrap_or((0, 0, 0, 0));
            (1, primary.0, primary.1, primary.2, primary.3, s.0, s.1, s.2, s.3)
        };
        if key == self.last_key {
            return;
        }
        self.last_key = key;

        let stride = self.w_px as usize * 4;
        let buf = unsafe { std::slice::from_raw_parts_mut(self.bits, stride * self.h_px as usize) };
        buf.fill(0);

        if visible {
            let paint = |rect: (i32, i32, i32, i32), out: &mut [u8]| {
                let x0 = rect.0.clamp(0, self.w_px);
                let y0 = rect.1.clamp(0, self.h_px);
                let x1 = rect.2.clamp(0, self.w_px);
                let y1 = rect.3.clamp(0, self.h_px);
                for y in y0..y1 {
                    let row = y as usize * stride;
                    for x in x0..x1 {
                        // Alpha 1/255 (premultiplied 0,0,0,1) = invisible yet receives all mouse events
                        out[row + x as usize * 4 + 3] = 1;
                    }
                }
            };
            paint(primary, buf);
            if let Some(sec) = secondary {
                paint(sec, buf);
            }
        }

        unsafe {
            let dst = POINT { x: x_px, y: y_px };
            let src = POINT { x: 0, y: 0 };
            let sz = SIZE { cx: self.w_px, cy: self.h_px };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let info = UPDATELAYEREDWINDOWINFO {
                cbSize: std::mem::size_of::<UPDATELAYEREDWINDOWINFO>() as u32,
                hdcDst: HDC::default(),
                pptDst: &dst,
                psize: &sz,
                hdcSrc: self.mem_dc,
                pptSrc: &src,
                crKey: COLORREF(0),
                pblend: &blend,
                dwFlags: ULW_ALPHA,
                prcDirty: std::ptr::null(),
            };
            let _ = UpdateLayeredWindowIndirect(self.hwnd, &info);
        }
    }
}

pub fn create_notch_windows(
    hit_wndproc: WNDPROC,
    visual_wndproc: WNDPROC,
    x_px: i32,
    y_px: i32,
    w_px: i32,
    h_px: i32,
    show_in_streams: bool,
) -> Option<(HWND, HWND)> {
    unsafe {
        let hinst: HINSTANCE = GetModuleHandleW(None).ok()?.into();

        let hit_cls = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: hit_wndproc,
            hInstance: hinst,
            hCursor: LoadCursorW(None, IDC_ARROW).ok().unwrap_or_default(),
            lpszClassName: w!("PrismDeckNotchHitCls"),
            ..Default::default()
        };
        let _ = RegisterClassExW(&hit_cls);

        let vis_cls = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: visual_wndproc,
            hInstance: hinst,
            lpszClassName: w!("PrismDeckNotchVisualCls"),
            ..Default::default()
        };
        let _ = RegisterClassExW(&vis_cls);

        let hit_hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("PrismDeckNotchHitCls"),
            w!("PrismDeck Notch Hit"),
            WS_POPUP,
            x_px,
            y_px,
            w_px,
            h_px,
            HWND::default(),
            None,
            hinst,
            None,
        )
        .ok()?;

        // Owned by `hit_hwnd` so visual glass always renders cleanly ABOVE the hit window.
        // Combine `WS_EX_NOREDIRECTIONBITMAP` (no white GDI surface in DWM) with
        // `WS_EX_LAYERED | WS_EX_TRANSPARENT` so 100% of mouse events pass straight through
        // to `hit_hwnd` (where alpha=1 receives clicks) or apps underneath (where alpha=0)!
        let vis_hwnd = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP
                | WS_EX_LAYERED
                | WS_EX_TRANSPARENT
                | WS_EX_TOPMOST
                | WS_EX_TOOLWINDOW
                | WS_EX_NOACTIVATE,
            w!("PrismDeckNotchVisualCls"),
            w!("PrismDeck Notch"),
            WS_POPUP,
            x_px,
            y_px,
            w_px,
            h_px,
            hit_hwnd,
            None,
            hinst,
            None,
        )
        .ok()?;

        apply_capture_affinity(vis_hwnd, show_in_streams);
        windows::Win32::UI::Shell::DragAcceptFiles(hit_hwnd, true);

        let _ = ShowWindow(hit_hwnd, SW_SHOWNOACTIVATE);
        let _ = ShowWindow(vis_hwnd, SW_SHOWNOACTIVATE);
        let _ = SetWindowPos(
            hit_hwnd,
            HWND_TOPMOST,
            x_px,
            y_px,
            w_px,
            h_px,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        let _ = SetWindowPos(
            vis_hwnd,
            HWND_TOPMOST,
            x_px,
            y_px,
            w_px,
            h_px,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        Some((hit_hwnd, vis_hwnd))
    }
}

pub fn enable_layered_fallback(hwnd: HWND) {
    if hwnd.is_invalid() || hwnd.0 as isize == 0 {
        return;
    }
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let cleared = ex & !(WS_EX_NOREDIRECTIONBITMAP.0 as isize);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, cleared | (WS_EX_LAYERED.0 as isize));
    }
}

pub fn apply_capture_affinity(hwnd: HWND, show_in_streams: bool) {
    if hwnd.is_invalid() || hwnd.0 as isize == 0 {
        return;
    }
    unsafe {
        let aff = if show_in_streams {
            WDA_NONE
        } else {
            WDA_EXCLUDEFROMCAPTURE
        };
        let _ = SetWindowDisplayAffinity(hwnd, aff);
    }
}

/// Temporarily allows keyboard focus for the inline To-do text field, then restores `WS_EX_NOACTIVATE`.
pub fn set_keyboard_focus_mode(hit_hwnd: HWND, want_focus: bool) {
    if hit_hwnd.is_invalid() || hit_hwnd.0 as isize == 0 {
        return;
    }
    unsafe {
        let ex = GetWindowLongPtrW(hit_hwnd, GWL_EXSTYLE);
        let bit = WS_EX_NOACTIVATE.0 as isize;
        if want_focus {
            SetWindowLongPtrW(hit_hwnd, GWL_EXSTYLE, ex & !bit);
            let _ = SetForegroundWindow(hit_hwnd);
            let _ = SetFocus(hit_hwnd);
        } else {
            SetWindowLongPtrW(hit_hwnd, GWL_EXSTYLE, ex | bit);
        }
    }
}

pub fn keep_notch_topmost(hit_hwnd: HWND, vis_hwnd: HWND) {
    unsafe {
        if !hit_hwnd.is_invalid() && hit_hwnd.0 as isize != 0 {
            if !IsWindowVisible(hit_hwnd).as_bool() {
                let _ = ShowWindow(hit_hwnd, SW_SHOWNOACTIVATE);
            }
            let _ = SetWindowPos(
                hit_hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            );
        }
        if !vis_hwnd.is_invalid() && vis_hwnd.0 as isize != 0 {
            if !IsWindowVisible(vis_hwnd).as_bool() {
                let _ = ShowWindow(vis_hwnd, SW_SHOWNOACTIVATE);
            }
            let _ = SetWindowPos(
                vis_hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            );
        }
    }
}

pub fn set_windows_visible(hit_hwnd: HWND, vis_hwnd: HWND, visible: bool) {
    unsafe {
        let cmd = if visible { SW_SHOWNOACTIVATE } else { SW_HIDE };
        let _ = ShowWindow(hit_hwnd, cmd);
        let _ = ShowWindow(vis_hwnd, cmd);
    }
}

#[allow(dead_code)]
pub fn move_window_rect(hwnd: HWND, r: RECT) {
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            r.left,
            r.top,
            r.right - r.left,
            r.bottom - r.top,
            SWP_NOACTIVATE,
        );
    }
}
