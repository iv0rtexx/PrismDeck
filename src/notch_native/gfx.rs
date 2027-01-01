//! Direct3D 11 + Direct2D 1.1 + DirectComposition renderer with premultiplied alpha.
//! Eliminates the `eframe`/OpenGL `Win+Shift+S` black box completely (DXGI_ALPHA_MODE_PREMULTIPLIED)
//! and falls back seamlessly to `UpdateLayeredWindowIndirect` (top-down 32-bit premultiplied DIB).

use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::OnceLock;
use windows::core::{s, w, Interface, Result, GUID, HRESULT};
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::{BOOL, COLORREF, E_NOTIMPL, HWND, POINT, RECT, SIZE};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::{
    IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};
use windows::Win32::UI::WindowsAndMessaging::{
    UpdateLayeredWindowIndirect, ULW_ALPHA, UPDATELAYEREDWINDOWINFO,
};

/// Logical color (`0..=255` straight RGBA).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba {
    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }
    pub const fn white(a: u8) -> Self {
        Self { r: 255, g: 255, b: 255, a }
    }
    #[allow(dead_code)]
    pub const fn black(a: u8) -> Self {
        Self { r: 0, g: 0, b: 0, a }
    }
    pub const fn with_alpha(self, a: u8) -> Self {
        Self { a, ..self }
    }
    pub fn scale_alpha(self, f: f32) -> Self {
        Self {
            a: ((self.a as f32 * f.clamp(0.0, 1.0)).round() as u8),
            ..self
        }
    }
    pub fn to_d2d(self) -> D2D1_COLOR_F {
        D2D1_COLOR_F {
            r: self.r as f32 / 255.0,
            g: self.g as f32 / 255.0,
            b: self.b as f32 / 255.0,
            a: self.a as f32 / 255.0,
        }
    }
}

/// Simple DIP rectangle.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl FRect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
    pub fn right(self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(self) -> f32 {
        self.y + self.h
    }
    pub fn cx(self) -> f32 {
        self.x + self.w * 0.5
    }
    pub fn cy(self) -> f32 {
        self.y + self.h * 0.5
    }
    pub fn contains(self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.right() && py >= self.y && py <= self.bottom()
    }
    pub fn expand(self, dx: f32, dy: f32) -> Self {
        Self::new(self.x - dx, self.y - dy, self.w + dx * 2.0, self.h + dy * 2.0)
    }
    pub fn shrink(self, d: f32) -> Self {
        Self::new(
            self.x + d,
            self.y + d,
            (self.w - d * 2.0).max(0.0),
            (self.h - d * 2.0).max(0.0),
        )
    }
    pub fn to_d2d(self) -> D2D_RECT_F {
        D2D_RECT_F {
            left: self.x,
            top: self.y,
            right: self.right(),
            bottom: self.bottom(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TextKey {
    pub size_tenths: u16,
    pub weight: u16,
    pub align: u8, // 0=left, 1=center, 2=right
    pub wrap: bool,
}

unsafe fn dcomp_create_device(dxgi: &IDXGIDevice) -> Result<IDCompositionDevice> {
    type CreateFn =
        unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT;
    static CREATE: OnceLock<CreateFn> = OnceLock::new();
    let func = match CREATE.get() {
        Some(f) => *f,
        None => {
            let lib = LoadLibraryExW(w!("dcomp.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)?;
            let Some(proc) = GetProcAddress(lib, s!("DCompositionCreateDevice")) else {
                return Err(E_NOTIMPL.into());
            };
            let f: CreateFn = std::mem::transmute(proc);
            *CREATE.get_or_init(|| f)
        }
    };
    let mut out = std::ptr::null_mut();
    let hr = func(dxgi.as_raw(), &IDCompositionDevice::IID, &mut out);
    hr.ok()?;
    Ok(IDCompositionDevice::from_raw(out))
}

struct GpuBackend {
    _d3d: ID3D11Device,
    _dcomp: IDCompositionDevice,
    _target: IDCompositionTarget,
    _visual: IDCompositionVisual,
    swap: IDXGISwapChain1,
    dc: ID2D1DeviceContext,
    _rt_bmp: ID2D1Bitmap1,
}

struct SoftBackend {
    rt: ID2D1DCRenderTarget,
    mem_dc: HDC,
    dib: HBITMAP,
    old_bmp: HGDIOBJ,
    bits: *mut u8,
    w_px: i32,
    h_px: i32,
}

impl Drop for SoftBackend {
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
        }
    }
}

enum Backend {
    Gpu(GpuBackend),
    Soft(SoftBackend),
}

pub struct Renderer {
    pub d2d_factory: ID2D1Factory1,
    pub dw_factory: IDWriteFactory,
    backend: Backend,
    formats: HashMap<TextKey, IDWriteTextFormat>,
    pub cover_bmp: Option<ID2D1Bitmap>,
    pub cover_ver: u64,
    pub clip_bmps: HashMap<u64, ID2D1Bitmap>,
    pub notif_icon_bmps: HashMap<u64, ID2D1Bitmap>,
    #[allow(dead_code)]
    pub w_px: i32,
    #[allow(dead_code)]
    pub h_px: i32,
    #[allow(dead_code)]
    pub dpi_scale: f32,
    pub is_gpu: bool,
    hwnd: HWND,
    x_px: i32,
    y_px: i32,
}

impl Renderer {
    pub fn new(hwnd: HWND, x_px: i32, y_px: i32, w_px: i32, h_px: i32, dpi_scale: f32) -> Result<Self> {
        unsafe {
            let opts = D2D1_FACTORY_OPTIONS::default();
            let d2d_factory: ID2D1Factory1 =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, Some(&opts))?;
            let dw_factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;

            let (backend, is_gpu) = match Self::init_gpu(&d2d_factory, hwnd, w_px, h_px, dpi_scale) {
                Ok(g) => (Backend::Gpu(g), true),
                Err(_) => {
                    let s = Self::init_soft(&d2d_factory, w_px, h_px, dpi_scale)?;
                    (Backend::Soft(s), false)
                }
            };

            Ok(Self {
                d2d_factory,
                dw_factory,
                backend,
                formats: HashMap::new(),
                cover_bmp: None,
                cover_ver: 0,
                clip_bmps: HashMap::new(),
                notif_icon_bmps: HashMap::new(),
                w_px,
                h_px,
                dpi_scale,
                is_gpu,
                hwnd,
                x_px,
                y_px,
            })
        }
    }

    /// Creates a pure offscreen software renderer (for `--bench-notch` captures & tests).
    #[allow(dead_code)]
    pub fn new_offscreen(w_px: i32, h_px: i32, dpi_scale: f32) -> Result<Self> {
        unsafe {
            let opts = D2D1_FACTORY_OPTIONS::default();
            let d2d_factory: ID2D1Factory1 =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, Some(&opts))?;
            let dw_factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let s = Self::init_soft(&d2d_factory, w_px, h_px, dpi_scale)?;
            Ok(Self {
                d2d_factory,
                dw_factory,
                backend: Backend::Soft(s),
                formats: HashMap::new(),
                cover_bmp: None,
                cover_ver: 0,
                clip_bmps: HashMap::new(),
                notif_icon_bmps: HashMap::new(),
                w_px,
                h_px,
                dpi_scale,
                is_gpu: false,
                hwnd: HWND::default(),
                x_px: 0,
                y_px: 0,
            })
        }
    }

    unsafe fn init_gpu(
        d2d_factory: &ID2D1Factory1,
        hwnd: HWND,
        w_px: i32,
        h_px: i32,
        dpi_scale: f32,
    ) -> Result<GpuBackend> {
        let mut d3d: Option<ID3D11Device> = None;
        let flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT;
        let levels = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_10_0];
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            None,
            flags,
            Some(&levels),
            D3D11_SDK_VERSION,
            Some(&mut d3d),
            None,
            None,
        )?;
        let d3d = d3d.ok_or_else(windows::core::Error::from_win32)?;
        let dxgi_dev: IDXGIDevice = d3d.cast()?;
        let adapter = dxgi_dev.GetAdapter()?;
        let dxgi_factory: IDXGIFactory2 = adapter.GetParent()?;

        let desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: w_px.max(1) as u32,
            Height: h_px.max(1) as u32,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            Stereo: BOOL(0),
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
            AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
            Flags: 0,
        };
        let swap = dxgi_factory.CreateSwapChainForComposition(&d3d, &desc, None)?;
        let dcomp = dcomp_create_device(&dxgi_dev)?;
        let target = dcomp.CreateTargetForHwnd(hwnd, true)?;
        let visual = dcomp.CreateVisual()?;
        visual.SetContent(&swap)?;
        target.SetRoot(&visual)?;
        dcomp.Commit()?;

        let d2d_dev = d2d_factory.CreateDevice(&dxgi_dev)?;
        let dc = d2d_dev.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
        let dpi = 96.0 * dpi_scale.max(1.0);
        dc.SetDpi(dpi, dpi);
        dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);

        let surface: IDXGISurface = swap.GetBuffer(0)?;
        let bp = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: dpi,
            dpiY: dpi,
            bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
            colorContext: std::mem::ManuallyDrop::new(None),
        };
        let rt_bmp = dc.CreateBitmapFromDxgiSurface(&surface, Some(&bp))?;
        dc.SetTarget(&rt_bmp);

        Ok(GpuBackend {
            _d3d: d3d,
            _dcomp: dcomp,
            _target: target,
            _visual: visual,
            swap,
            dc,
            _rt_bmp: rt_bmp,
        })
    }

    unsafe fn init_soft(
        d2d_factory: &ID2D1Factory1,
        w_px: i32,
        h_px: i32,
        dpi_scale: f32,
    ) -> Result<SoftBackend> {
        let screen = GetDC(HWND::default());
        let mem_dc = CreateCompatibleDC(screen);
        let _ = ReleaseDC(HWND::default(), screen);
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w_px,
                biHeight: -h_px, // top-down DIB
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits_ptr: *mut c_void = std::ptr::null_mut();
        let dib = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits_ptr, None, 0)?;
        let old_bmp = SelectObject(mem_dc, dib);

        let dpi = 96.0 * dpi_scale.max(1.0);
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: dpi,
            dpiY: dpi,
            usage: D2D1_RENDER_TARGET_USAGE_NONE,
            minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
        };
        let rt = d2d_factory.CreateDCRenderTarget(&props)?;
        rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        let rc = RECT { left: 0, top: 0, right: w_px, bottom: h_px };
        rt.BindDC(mem_dc, &rc)?;
        Ok(SoftBackend {
            rt,
            mem_dc,
            dib,
            old_bmp,
            bits: bits_ptr as *mut u8,
            w_px,
            h_px,
        })
    }

    #[allow(dead_code)]
    pub fn set_position(&mut self, x_px: i32, y_px: i32) {
        self.x_px = x_px;
        self.y_px = y_px;
    }

    pub fn upload_cover_pbgra(&mut self, ver: u64, w: u32, h: u32, pbgra: &[u8]) {
        if self.cover_ver == ver && self.cover_bmp.is_some() {
            return;
        }
        self.cover_ver = ver;
        let props = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
        };
        let bmp = unsafe {
            match &self.backend {
                Backend::Gpu(g) => ID2D1RenderTarget::CreateBitmap(
                    &g.dc,
                    D2D_SIZE_U { width: w, height: h },
                    Some(pbgra.as_ptr().cast()),
                    w * 4,
                    &props,
                ),
                Backend::Soft(s) => s.rt.CreateBitmap(
                    D2D_SIZE_U { width: w, height: h },
                    Some(pbgra.as_ptr().cast()),
                    w * 4,
                    &props,
                ),
            }
        }
        .ok();
        self.cover_bmp = bmp;
    }

    pub fn clear_cover(&mut self, ver: u64) {
        self.cover_ver = ver;
        self.cover_bmp = None;
    }

    pub fn upload_clip_thumb(&mut self, id: u64, w: u32, h: u32, pbgra: &[u8]) {
        if self.clip_bmps.contains_key(&id) {
            return;
        }
        let props = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
        };
        let bmp = unsafe {
            match &self.backend {
                Backend::Gpu(g) => ID2D1RenderTarget::CreateBitmap(
                    &g.dc,
                    D2D_SIZE_U { width: w, height: h },
                    Some(pbgra.as_ptr().cast()),
                    w * 4,
                    &props,
                ),
                Backend::Soft(s) => s.rt.CreateBitmap(
                    D2D_SIZE_U { width: w, height: h },
                    Some(pbgra.as_ptr().cast()),
                    w * 4,
                    &props,
                ),
            }
        }
        .ok();
        if let Some(b) = bmp {
            self.clip_bmps.insert(id, b);
        }
    }

    pub fn upload_notif_icon(&mut self, key: u64, w: u32, h: u32, pbgra: &[u8]) {
        if key == 0 || w == 0 || h == 0 || pbgra.len() < (w * h * 4) as usize {
            return;
        }
        if self.notif_icon_bmps.contains_key(&key) {
            return;
        }
        if self.notif_icon_bmps.len() >= 64 {
            self.notif_icon_bmps.clear();
        }
        let props = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
        };
        let bmp = unsafe {
            match &self.backend {
                Backend::Gpu(g) => ID2D1RenderTarget::CreateBitmap(
                    &g.dc,
                    D2D_SIZE_U { width: w, height: h },
                    Some(pbgra.as_ptr().cast()),
                    w * 4,
                    &props,
                ),
                Backend::Soft(s) => s.rt.CreateBitmap(
                    D2D_SIZE_U { width: w, height: h },
                    Some(pbgra.as_ptr().cast()),
                    w * 4,
                    &props,
                ),
            }
        }
        .ok();
        if let Some(b) = bmp {
            self.notif_icon_bmps.insert(key, b);
        }
    }

    pub fn draw_notif_icon_rounded(&self, key: u64, r: FRect, rad: f32) -> bool {
        if key == 0 {
            return false;
        }
        let Some(bmp) = self.notif_icon_bmps.get(&key) else { return false };
        let Some(geom) = self.pill_geometry(r, rad, rad, rad, rad) else { return false };
        unsafe {
            let Ok(layer) = self.rt().CreateLayer(None) else { return false };
            let mask: Option<ID2D1Geometry> = geom.cast().ok();
            let params = D2D1_LAYER_PARAMETERS {
                contentBounds: r.to_d2d(),
                geometricMask: std::mem::ManuallyDrop::new(mask),
                maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                maskTransform: Matrix3x2::identity(),
                opacity: 1.0,
                opacityBrush: std::mem::ManuallyDrop::new(None),
                layerOptions: D2D1_LAYER_OPTIONS_NONE,
            };
            self.rt().PushLayer(&params, &layer);
            self.rt().DrawBitmap(
                bmp,
                Some(&r.to_d2d()),
                1.0,
                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                None,
            );
            self.rt().PopLayer();
            let _ = std::mem::ManuallyDrop::into_inner(params.geometricMask);
            let _ = std::mem::ManuallyDrop::into_inner(params.opacityBrush);
        }
        true
    }

    pub fn draw_clip_thumb_rounded(&self, id: u64, r: FRect, rad: f32) -> bool {
        let Some(bmp) = self.clip_bmps.get(&id) else { return false };
        let Some(geom) = self.pill_geometry(r, rad, rad, rad, rad) else { return false };
        unsafe {
            let Ok(layer) = self.rt().CreateLayer(None) else { return false };
            let mask: Option<ID2D1Geometry> = geom.cast().ok();
            let params = D2D1_LAYER_PARAMETERS {
                contentBounds: r.to_d2d(),
                geometricMask: std::mem::ManuallyDrop::new(mask),
                maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                maskTransform: Matrix3x2::identity(),
                opacity: 1.0,
                opacityBrush: std::mem::ManuallyDrop::new(None),
                layerOptions: D2D1_LAYER_OPTIONS_NONE,
            };
            self.rt().PushLayer(&params, &layer);
            self.rt().DrawBitmap(
                bmp,
                Some(&r.to_d2d()),
                1.0,
                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                None,
            );
            self.rt().PopLayer();
            let _ = std::mem::ManuallyDrop::into_inner(params.geometricMask);
            let _ = std::mem::ManuallyDrop::into_inner(params.opacityBrush);
        }
        true
    }

    /// Reads premultiplied BGRA pixels from the software DIB (used for PNG/BMP captures).
    #[allow(dead_code)]
    pub fn read_soft_pbgra(&self) -> Option<&[u8]> {
        match &self.backend {
            Backend::Soft(s) => Some(unsafe {
                std::slice::from_raw_parts(s.bits, (s.w_px * s.h_px * 4) as usize)
            }),
            Backend::Gpu(_) => None,
        }
    }

    pub fn rt(&self) -> &ID2D1RenderTarget {
        match &self.backend {
            Backend::Gpu(g) => unsafe { &*( &g.dc as *const ID2D1DeviceContext as *const ID2D1RenderTarget) },
            Backend::Soft(s) => unsafe { &*( &s.rt as *const ID2D1DCRenderTarget as *const ID2D1RenderTarget) },
        }
    }

    pub fn begin_frame(&mut self) {
        unsafe {
            match &self.backend {
                Backend::Gpu(g) => {
                    g.dc.BeginDraw();
                    g.dc.Clear(Some(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }));
                }
                Backend::Soft(s) => {
                    s.rt.BeginDraw();
                    s.rt.Clear(Some(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }));
                }
            }
        }
    }

    /// Ends the D2D frame and presents with premultiplied alpha (`zero black box` in both GPU & Soft!).
    pub fn end_frame(&mut self) -> Result<()> {
        unsafe {
            match &self.backend {
                Backend::Gpu(g) => {
                    g.dc.EndDraw(None, None)?;
                    g.swap.Present(1, DXGI_PRESENT(0)).ok()?;
                    Ok(())
                }
                Backend::Soft(s) => {
                    s.rt.EndDraw(None, None)?;
                    if !self.hwnd.is_invalid() && self.hwnd.0 as isize != 0 {
                        let dst = POINT { x: self.x_px, y: self.y_px };
                        let src = POINT { x: 0, y: 0 };
                        let sz = SIZE { cx: s.w_px, cy: s.h_px };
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
                            hdcSrc: s.mem_dc,
                            pptSrc: &src,
                            crKey: COLORREF(0),
                            pblend: &blend,
                            dwFlags: ULW_ALPHA,
                            prcDirty: std::ptr::null(),
                        };
                        if !UpdateLayeredWindowIndirect(self.hwnd, &info).as_bool() {
                            return Err(windows::core::Error::from_win32());
                        }
                    }
                    Ok(())
                }
            }
        }
    }

    pub fn text_format(
        &mut self,
        size: f32,
        weight: DWRITE_FONT_WEIGHT,
        align: u8,
        wrap: bool,
    ) -> Option<IDWriteTextFormat> {
        let key = TextKey {
            size_tenths: (size * 10.0).round() as u16,
            weight: weight.0 as u16,
            align,
            wrap,
        };
        if let Some(f) = self.formats.get(&key) {
            return Some(f.clone());
        }
        let fmt = unsafe {
            let fmt = self
                .dw_factory
                .CreateTextFormat(
                    w!("Segoe UI Variable Display"),
                    None,
                    weight,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size,
                    w!("en-US"),
                )
                .or_else(|_| {
                    self.dw_factory.CreateTextFormat(
                        w!("Segoe UI"),
                        None,
                        weight,
                        DWRITE_FONT_STYLE_NORMAL,
                        DWRITE_FONT_STRETCH_NORMAL,
                        size,
                        w!("en-US"),
                    )
                })
                .ok()?;
            let ha = match align {
                1 => DWRITE_TEXT_ALIGNMENT_CENTER,
                2 => DWRITE_TEXT_ALIGNMENT_TRAILING,
                _ => DWRITE_TEXT_ALIGNMENT_LEADING,
            };
            let _ = fmt.SetTextAlignment(ha);
            let _ = fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            let _ = fmt.SetWordWrapping(if wrap {
                DWRITE_WORD_WRAPPING_WRAP
            } else {
                DWRITE_WORD_WRAPPING_NO_WRAP
            });
            fmt
        };
        self.formats.insert(key, fmt.clone());
        Some(fmt)
    }

    pub fn solid_brush(&self, c: Rgba) -> Option<ID2D1SolidColorBrush> {
        unsafe { self.rt().CreateSolidColorBrush(&c.to_d2d(), None).ok() }
    }

    pub fn linear_brush(
        &self,
        p0: (f32, f32),
        p1: (f32, f32),
        stops: &[(f32, Rgba)],
    ) -> Option<ID2D1LinearGradientBrush> {
        let gs: Vec<D2D1_GRADIENT_STOP> = stops
            .iter()
            .map(|(pos, col)| D2D1_GRADIENT_STOP { position: *pos, color: col.to_d2d() })
            .collect();
        unsafe {
            let coll = self
                .rt()
                .CreateGradientStopCollection(&gs, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
                .ok()?;
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: D2D_POINT_2F { x: p0.0, y: p0.1 },
                endPoint: D2D_POINT_2F { x: p1.0, y: p1.1 },
            };
            self.rt().CreateLinearGradientBrush(&props, None, &coll).ok()
        }
    }

    pub fn radial_brush(
        &self,
        cx: f32,
        cy: f32,
        rx: f32,
        ry: f32,
        stops: &[(f32, Rgba)],
    ) -> Option<ID2D1RadialGradientBrush> {
        let gs: Vec<D2D1_GRADIENT_STOP> = stops
            .iter()
            .map(|(pos, col)| D2D1_GRADIENT_STOP { position: *pos, color: col.to_d2d() })
            .collect();
        unsafe {
            let coll = self
                .rt()
                .CreateGradientStopCollection(&gs, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
                .ok()?;
            let props = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                center: D2D_POINT_2F { x: cx, y: cy },
                gradientOriginOffset: D2D_POINT_2F { x: 0.0, y: 0.0 },
                radiusX: rx.max(1.0),
                radiusY: ry.max(1.0),
            };
            self.rt().CreateRadialGradientBrush(&props, None, &coll).ok()
        }
    }

    /// Builds an exact per-corner rounded rectangle path geometry (supports flush top `nw=ne=0`
    /// hardware notch cutouts AND full capsule pills with zero corner clipping artifacts!).
    pub fn pill_geometry(
        &self,
        r: FRect,
        nw: f32,
        ne: f32,
        sw: f32,
        se: f32,
    ) -> Option<ID2D1PathGeometry> {
        let max_r = (r.w * 0.5).min(r.h * 0.5);
        let nw = nw.clamp(0.0, max_r);
        let ne = ne.clamp(0.0, max_r);
        let sw = sw.clamp(0.0, max_r);
        let se = se.clamp(0.0, max_r);
        let x0 = r.x;
        let y0 = r.y;
        let x1 = r.right();
        let y1 = r.bottom();
        let arc = |x: f32, y: f32, rad: f32| D2D1_ARC_SEGMENT {
            point: D2D_POINT_2F { x, y },
            size: D2D_SIZE_F { width: rad, height: rad },
            rotationAngle: 0.0,
            sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
            arcSize: D2D1_ARC_SIZE_SMALL,
        };
        unsafe {
            let geom = self.d2d_factory.CreatePathGeometry().ok()?;
            let sink = geom.Open().ok()?;
            sink.BeginFigure(D2D_POINT_2F { x: x0 + nw, y: y0 }, D2D1_FIGURE_BEGIN_FILLED);
            sink.AddLine(D2D_POINT_2F { x: x1 - ne, y: y0 });
            if ne > 0.2 {
                sink.AddArc(&arc(x1, y0 + ne, ne));
            }
            sink.AddLine(D2D_POINT_2F { x: x1, y: y1 - se });
            if se > 0.2 {
                sink.AddArc(&arc(x1 - se, y1, se));
            }
            sink.AddLine(D2D_POINT_2F { x: x0 + sw, y: y1 });
            if sw > 0.2 {
                sink.AddArc(&arc(x0, y1 - sw, sw));
            }
            sink.AddLine(D2D_POINT_2F { x: x0, y: y0 + nw });
            if nw > 0.2 {
                sink.AddArc(&arc(x0 + nw, y0, nw));
            }
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            sink.Close().ok()?;
            Some(geom.into())
        }
    }

    pub fn fill_rr(&self, r: FRect, rad: f32, c: Rgba) {
        if let Some(b) = self.solid_brush(c) {
            unsafe {
                self.rt().FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT { rect: r.to_d2d(), radiusX: rad, radiusY: rad },
                    &b,
                );
            }
        }
    }

    pub fn stroke_rr(&self, r: FRect, rad: f32, w: f32, c: Rgba) {
        if let Some(b) = self.solid_brush(c) {
            unsafe {
                self.rt().DrawRoundedRectangle(
                    &D2D1_ROUNDED_RECT { rect: r.to_d2d(), radiusX: rad, radiusY: rad },
                    &b,
                    w,
                    None,
                );
            }
        }
    }

    pub fn fill_ellipse(&self, cx: f32, cy: f32, rx: f32, ry: f32, c: Rgba) {
        if let Some(b) = self.solid_brush(c) {
            unsafe {
                self.rt().FillEllipse(
                    &D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: cy }, radiusX: rx, radiusY: ry },
                    &b,
                );
            }
        }
    }

    pub fn stroke_ellipse(&self, cx: f32, cy: f32, rx: f32, ry: f32, w: f32, c: Rgba) {
        if let Some(b) = self.solid_brush(c) {
            unsafe {
                self.rt().DrawEllipse(
                    &D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: cy }, radiusX: rx, radiusY: ry },
                    &b,
                    w,
                    None,
                );
            }
        }
    }

    pub fn line(&self, x0: f32, y0: f32, x1: f32, y1: f32, w: f32, c: Rgba) {
        if let Some(b) = self.solid_brush(c) {
            unsafe {
                self.rt().DrawLine(
                    D2D_POINT_2F { x: x0, y: y0 },
                    D2D_POINT_2F { x: x1, y: y1 },
                    &b,
                    w,
                    None,
                );
            }
        }
    }

    /// Draws an arc from `start_deg` sweeping `sweep_deg` clockwise (`-90` = top 12 o'clock).
    #[allow(clippy::too_many_arguments)]
    pub fn stroke_arc(&self, cx: f32, cy: f32, r: f32, start_deg: f32, sweep_deg: f32, w: f32, c: Rgba) {
        if sweep_deg.abs() < 0.5 || r < 1.0 {
            return;
        }
        let sweep = sweep_deg.clamp(-359.5, 359.5);
        let a0 = start_deg.to_radians();
        let a1 = (start_deg + sweep).to_radians();
        let p0 = D2D_POINT_2F { x: cx + a0.cos() * r, y: cy + a0.sin() * r };
        let p1 = D2D_POINT_2F { x: cx + a1.cos() * r, y: cy + a1.sin() * r };
        let Some(b) = self.solid_brush(c) else { return };
        unsafe {
            let Ok(geom) = self.d2d_factory.CreatePathGeometry() else { return };
            let Ok(sink) = geom.Open() else { return };
            sink.BeginFigure(p0, D2D1_FIGURE_BEGIN_HOLLOW);
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: p1,
                size: D2D_SIZE_F { width: r, height: r },
                rotationAngle: 0.0,
                sweepDirection: if sweep >= 0.0 {
                    D2D1_SWEEP_DIRECTION_CLOCKWISE
                } else {
                    D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE
                },
                arcSize: if sweep.abs() > 180.0 {
                    D2D1_ARC_SIZE_LARGE
                } else {
                    D2D1_ARC_SIZE_SMALL
                },
            });
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            if sink.Close().is_ok() {
                self.rt().DrawGeometry(&geom, &b, w, None);
            }
        }
    }

    /// Draws Unicode text (native DirectWrite HarfBuzz/Uniscribe RTL + Arabic + ellipsis!).
    #[allow(clippy::too_many_arguments)]
    pub fn draw_text(
        &mut self,
        text: &str,
        r: FRect,
        size: f32,
        weight: DWRITE_FONT_WEIGHT,
        color: Rgba,
        align: u8,
        tabular: bool,
        wrap: bool,
    ) {
        if text.is_empty() || r.w < 2.0 || r.h < 2.0 {
            return;
        }
        let Some(fmt) = self.text_format(size, weight, align, wrap) else { return };
        let Some(brush) = self.solid_brush(color) else { return };
        let wide: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            let Ok(layout) = self.dw_factory.CreateTextLayout(&wide, &fmt, r.w, r.h) else {
                return;
            };
            // Automatic RTL reading direction when text contains Arabic characters
            if text.chars().any(|c| ('\u{0600}'..='\u{06FF}').contains(&c) || ('\u{0750}'..='\u{077F}').contains(&c)) {
                let _ = layout.SetReadingDirection(DWRITE_READING_DIRECTION_RIGHT_TO_LEFT);
            }
            if !wrap {
                let trim = DWRITE_TRIMMING {
                    granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                    delimiter: 0,
                    delimiterCount: 0,
                };
                if let Ok(ell) = self.dw_factory.CreateEllipsisTrimmingSign(&fmt) {
                    let _ = layout.SetTrimming(&trim, &ell);
                }
            }
            if tabular {
                if let Ok(typo) = self.dw_factory.CreateTypography() {
                    let feat = DWRITE_FONT_FEATURE {
                        nameTag: DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES,
                        parameter: 1,
                    };
                    if typo.AddFontFeature(feat).is_ok() {
                        let range = DWRITE_TEXT_RANGE {
                            startPosition: 0,
                            length: wide.len() as u32,
                        };
                        let _ = layout.SetTypography(&typo, range);
                    }
                }
            }
            self.rt().DrawTextLayout(
                D2D_POINT_2F { x: r.x, y: r.y },
                &layout,
                &brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
            );
        }
    }

    pub fn draw_cover_rounded(&self, r: FRect, rad: f32, opacity: f32) -> bool {
        let Some(ref bmp) = self.cover_bmp else { return false };
        let Some(geom) = self.pill_geometry(r, rad, rad, rad, rad) else { return false };
        unsafe {
            let Ok(layer) = self.rt().CreateLayer(None) else { return false };
            let mask: Option<ID2D1Geometry> = geom.cast().ok();
            let params = D2D1_LAYER_PARAMETERS {
                contentBounds: r.to_d2d(),
                geometricMask: std::mem::ManuallyDrop::new(mask),
                maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                maskTransform: Matrix3x2::identity(),
                opacity: opacity.clamp(0.0, 1.0),
                opacityBrush: std::mem::ManuallyDrop::new(None),
                layerOptions: D2D1_LAYER_OPTIONS_NONE,
            };
            self.rt().PushLayer(&params, &layer);
            self.rt().DrawBitmap(
                bmp,
                Some(&r.to_d2d()),
                1.0,
                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                None,
            );
            self.rt().PopLayer();
            let _ = std::mem::ManuallyDrop::into_inner(params.geometricMask);
            let _ = std::mem::ManuallyDrop::into_inner(params.opacityBrush);
        }
        true
    }

    /// Draws the album cover inside a smoothly rotating circular vinyl/disc mask.
    pub fn draw_cover_spinning_circle(
        &self,
        cx: f32,
        cy: f32,
        radius: f32,
        angle_rad: f32,
        opacity: f32,
    ) -> bool {
        let Some(ref bmp) = self.cover_bmp else { return false };
        let r = FRect::new(cx - radius, cy - radius, radius * 2.0, radius * 2.0);
        let Some(geom) = self.pill_geometry(r, radius, radius, radius, radius) else { return false };
        unsafe {
            let Ok(layer) = self.rt().CreateLayer(None) else { return false };
            let mask: Option<ID2D1Geometry> = geom.cast().ok();
            let params = D2D1_LAYER_PARAMETERS {
                contentBounds: r.to_d2d(),
                geometricMask: std::mem::ManuallyDrop::new(mask),
                maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                maskTransform: Matrix3x2::identity(),
                opacity: opacity.clamp(0.0, 1.0),
                opacityBrush: std::mem::ManuallyDrop::new(None),
                layerOptions: D2D1_LAYER_OPTIONS_NONE,
            };
            self.rt().PushLayer(&params, &layer);
            let mut prev = Matrix3x2::identity();
            self.rt().GetTransform(&mut prev);
            let deg = angle_rad.to_degrees();
            let rot = Matrix3x2::rotation(deg, cx, cy);
            self.rt().SetTransform(&(rot * prev));
            self.rt().DrawBitmap(
                bmp,
                Some(&r.to_d2d()),
                1.0,
                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                None,
            );
            self.rt().SetTransform(&prev);
            self.rt().PopLayer();
            let _ = std::mem::ManuallyDrop::into_inner(params.geometricMask);
            let _ = std::mem::ManuallyDrop::into_inner(params.opacityBrush);
        }
        true
    }

    /// Pushes a per-corner rounded-rect clip layer onto the render target.
    /// Call `pop_layer()` after drawing — guarantees 100% edge-to-edge full-bleed color!
    pub fn push_pill_clip(
        &self,
        r: FRect,
        nw: f32,
        ne: f32,
        sw: f32,
        se: f32,
        opacity: f32,
    ) -> Option<(ID2D1Layer, ID2D1PathGeometry)> {
        let geom = self.pill_geometry(r, nw, ne, sw, se)?;
        unsafe {
            let layer = self.rt().CreateLayer(None).ok()?;
            let mask: Option<ID2D1Geometry> = geom.cast().ok();
            let params = D2D1_LAYER_PARAMETERS {
                contentBounds: r.to_d2d(),
                geometricMask: std::mem::ManuallyDrop::new(mask),
                maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                maskTransform: Matrix3x2::identity(),
                opacity: opacity.clamp(0.0, 1.0),
                opacityBrush: std::mem::ManuallyDrop::new(None),
                layerOptions: D2D1_LAYER_OPTIONS_NONE,
            };
            self.rt().PushLayer(&params, &layer);
            let _ = std::mem::ManuallyDrop::into_inner(params.geometricMask);
            let _ = std::mem::ManuallyDrop::into_inner(params.opacityBrush);
            Some((layer, geom))
        }
    }

    pub fn pop_layer(&self) {
        unsafe {
            self.rt().PopLayer();
        }
    }
}
