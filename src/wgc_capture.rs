use crate::liquid_glass::BackdropFrame;
use windows::core::Interface;
use windows::Graphics::Capture::{
    Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession,
};
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_11_0};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D, D3D11_BOX,
    D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAPPED_SUBRESOURCE,
    D3D11_MAP_READ, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, HMONITOR, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::WinRT::Direct3D11::{
    CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess,
};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};

/// Lightweight Windows Graphics Capture (WGC) monitor session for hardware-accelerated
/// live blur fallback. Dropping this struct cleanly closes the `GraphicsCaptureSession`
/// and `Direct3D11CaptureFramePool` and releases all D3D11 resources (called on `SW_HIDE`).
pub struct WgcCaptureSession {
    ro_inited: bool,
    monitor: HMONITOR,
    mon_rect: (i32, i32, i32, i32), // (left, top, width, height)
    d3d_device: ID3D11Device,
    d3d_context: ID3D11DeviceContext,
    frame_pool: Option<Direct3D11CaptureFramePool>,
    session: Option<GraphicsCaptureSession>,
    staging: Option<(ID3D11Texture2D, u32, u32)>,
}

impl WgcCaptureSession {
    /// Starts a WGC capture session for the monitor containing physical screen point `(x, y)`.
    pub fn start_for_point(x: i32, y: i32) -> Option<Self> {
        unsafe {
            let ro_inited = RoInitialize(RO_INIT_MULTITHREADED).is_ok();
            let mon = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
            if mon.0.is_null() {
                if ro_inited {
                    RoUninitialize();
                }
                return None;
            }
            let mut info = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if !GetMonitorInfoW(mon, &mut info).as_bool() {
                if ro_inited {
                    RoUninitialize();
                }
                return None;
            }
            let r = info.rcMonitor;
            let mon_rect = (r.left, r.top, (r.right - r.left).max(1), (r.bottom - r.top).max(1));

            let mut d3d_device_opt: Option<ID3D11Device> = None;
            let mut d3d_context_opt: Option<ID3D11DeviceContext> = None;
            let feature_levels = [D3D_FEATURE_LEVEL_11_0];
            let hr = D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                None,
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&feature_levels),
                D3D11_SDK_VERSION,
                Some(&mut d3d_device_opt),
                None,
                Some(&mut d3d_context_opt),
            );
            let (Some(d3d_device), Some(d3d_context)) = (d3d_device_opt, d3d_context_opt) else {
                let _ = hr;
                if ro_inited {
                    RoUninitialize();
                }
                return None;
            };

            let dxgi_device: IDXGIDevice = match d3d_device.cast() {
                Ok(d) => d,
                Err(_) => {
                    if ro_inited {
                        RoUninitialize();
                    }
                    return None;
                }
            };
            let inspectable = match CreateDirect3D11DeviceFromDXGIDevice(&dxgi_device) {
                Ok(i) => i,
                Err(_) => {
                    if ro_inited {
                        RoUninitialize();
                    }
                    return None;
                }
            };
            let winrt_device: IDirect3DDevice = match inspectable.cast() {
                Ok(d) => d,
                Err(_) => {
                    if ro_inited {
                        RoUninitialize();
                    }
                    return None;
                }
            };

            let interop = match windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>() {
                Ok(i) => i,
                Err(_) => {
                    if ro_inited {
                        RoUninitialize();
                    }
                    return None;
                }
            };
            let item: GraphicsCaptureItem = match interop.CreateForMonitor(mon) {
                Ok(it) => it,
                Err(_) => {
                    if ro_inited {
                        RoUninitialize();
                    }
                    return None;
                }
            };
            let size = match item.Size() {
                Ok(s) if s.Width > 0 && s.Height > 0 => s,
                _ => {
                    if ro_inited {
                        RoUninitialize();
                    }
                    return None;
                }
            };

            let frame_pool = match Direct3D11CaptureFramePool::CreateFreeThreaded(
                &winrt_device,
                DirectXPixelFormat::B8G8R8A8UIntNormalized,
                1,
                size,
            ) {
                Ok(fp) => fp,
                Err(_) => {
                    if ro_inited {
                        RoUninitialize();
                    }
                    return None;
                }
            };

            let session = match frame_pool.CreateCaptureSession(&item) {
                Ok(s) => s,
                Err(_) => {
                    let _ = frame_pool.Close();
                    if ro_inited {
                        RoUninitialize();
                    }
                    return None;
                }
            };

            // Hide cursor and yellow capture border where supported (Windows 11+)
            let _ = session.SetIsCursorCaptureEnabled(false);
            let _ = session.SetIsBorderRequired(false);
            if session.StartCapture().is_err() {
                let _ = session.Close();
                let _ = frame_pool.Close();
                if ro_inited {
                    RoUninitialize();
                }
                return None;
            }

            Some(Self {
                ro_inited,
                monitor: mon,
                mon_rect,
                d3d_device,
                d3d_context,
                frame_pool: Some(frame_pool),
                session: Some(session),
                staging: None,
            })
        }
    }

    pub fn matches_point(&self, x: i32, y: i32) -> bool {
        unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST) == self.monitor }
    }

    /// Reads the latest WGC frame (non-blocking) and copies only the cropped `target_rc`
    /// `(left, top, right, bottom)` sub-region to CPU RGBA pixels.
    pub fn try_capture_region(
        &mut self,
        target_rc: (i32, i32, i32, i32),
        version: u64,
    ) -> Option<BackdropFrame> {
        let fp = self.frame_pool.as_ref()?;
        let frame = fp.TryGetNextFrame().ok()?;
        let surface = frame.Surface().ok()?;
        let access: IDirect3DDxgiInterfaceAccess = surface.cast().ok()?;
        let src_tex: ID3D11Texture2D = unsafe { access.GetInterface().ok()? };

        let mut src_desc = D3D11_TEXTURE2D_DESC::default();
        unsafe { src_tex.GetDesc(&mut src_desc) };
        let tex_w = src_desc.Width as i32;
        let tex_h = src_desc.Height as i32;
        if tex_w <= 0 || tex_h <= 0 {
            let _ = frame.Close();
            return None;
        }

        let rel_l = (target_rc.0 - self.mon_rect.0).clamp(0, tex_w - 1);
        let rel_t = (target_rc.1 - self.mon_rect.1).clamp(0, tex_h - 1);
        let rel_r = (target_rc.2 - self.mon_rect.0).clamp(rel_l + 1, tex_w);
        let rel_b = (target_rc.3 - self.mon_rect.1).clamp(rel_t + 1, tex_h);
        let crop_w = (rel_r - rel_l) as u32;
        let crop_h = (rel_b - rel_t) as u32;
        if crop_w == 0 || crop_h == 0 || crop_w > 4096 || crop_h > 2560 {
            let _ = frame.Close();
            return None;
        }

        // Reuse or allocate a small staging texture matching only the pill rect
        let need_new = match &self.staging {
            Some((_, w, h)) => *w != crop_w || *h != crop_h,
            None => true,
        };
        if need_new {
            let desc = D3D11_TEXTURE2D_DESC {
                Width: crop_w,
                Height: crop_h,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_STAGING,
                BindFlags: 0,
                CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                MiscFlags: 0,
            };
            let mut stg_opt: Option<ID3D11Texture2D> = None;
            if unsafe { self.d3d_device.CreateTexture2D(&desc, None, Some(&mut stg_opt)) }.is_err() {
                let _ = frame.Close();
                return None;
            }
            let stg = stg_opt?;
            self.staging = Some((stg, crop_w, crop_h));
        }

        let (ref stg_tex, _, _) = self.staging.as_ref()?;
        let src_box = D3D11_BOX {
            left: rel_l as u32,
            top: rel_t as u32,
            front: 0,
            right: rel_r as u32,
            bottom: rel_b as u32,
            back: 1,
        };

        let mut rgba = vec![0u8; (crop_w * crop_h * 4) as usize];
        let mapped_ok = unsafe {
            self.d3d_context.CopySubresourceRegion(
                stg_tex,
                0,
                0,
                0,
                0,
                &src_tex,
                0,
                Some(&src_box),
            );
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            if self
                .d3d_context
                .Map(stg_tex, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                .is_ok()
            {
                let row_pitch = mapped.RowPitch as usize;
                let base_ptr = mapped.pData as *const u8;
                let dst_stride = (crop_w * 4) as usize;
                for y in 0..crop_h as usize {
                    let src_row = std::slice::from_raw_parts(base_ptr.add(y * row_pitch), dst_stride);
                    let dst_row = &mut rgba[y * dst_stride..(y + 1) * dst_stride];
                    for (s, d) in src_row.chunks_exact(4).zip(dst_row.chunks_exact_mut(4)) {
                        d[0] = s[2]; // R
                        d[1] = s[1]; // G
                        d[2] = s[0]; // B
                        d[3] = 255;
                    }
                }
                self.d3d_context.Unmap(stg_tex, 0);
                true
            } else {
                false
            }
        };

        let _ = frame.Close();
        if !mapped_ok {
            return None;
        }

        Some(BackdropFrame {
            width: crop_w,
            height: crop_h,
            rgba: std::sync::Arc::from(rgba),
            version,
            screen_x: self.mon_rect.0 + rel_l,
            screen_y: self.mon_rect.1 + rel_t,
            screen_w: crop_w as i32,
            screen_h: crop_h as i32,
        })
    }
}

impl Drop for WgcCaptureSession {
    fn drop(&mut self) {
        if let Some(s) = self.session.take() {
            let _ = s.Close();
        }
        if let Some(fp) = self.frame_pool.take() {
            let _ = fp.Close();
        }
        self.staging = None;
        if self.ro_inited {
            unsafe {
                RoUninitialize();
            }
            self.ro_inited = false;
        }
    }
}
