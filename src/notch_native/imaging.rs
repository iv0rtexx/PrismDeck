//! Native Windows WIC image decoder (JPEG, PNG, BMP, GIF, TIFF, WebP).
//! Zero external crate codecs required — outputs premultiplied BGRA ready for Direct2D.

use windows::core::Interface;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};

struct ComGuard(bool);

impl ComGuard {
    fn new() -> Self {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        Self(hr.is_ok())
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

/// Decodes arbitrary image bytes (JPEG/PNG/BMP/GIF/WebP/TIFF) into premultiplied BGRA
/// scaled down to fit within `max_px × max_px` (never upscales).
#[allow(dead_code)]
pub fn decode_image_pbgra(bytes: &[u8], max_px: u32) -> Option<(u32, u32, Vec<u8>)> {
    if bytes.is_empty() || bytes.len() > 16 * 1024 * 1024 {
        return None;
    }
    let _com = ComGuard::new();
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let stream = factory.CreateStream().ok()?;
        stream.InitializeFromMemory(bytes).ok()?;
        let decoder = factory
            .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)
            .ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        let source: IWICBitmapSource = frame.cast().ok()?;
        let (mut w, mut h) = (0u32, 0u32);
        source.GetSize(&mut w, &mut h).ok()?;
        if w == 0 || h == 0 {
            return None;
        }
        let limit = max_px.clamp(32, 512);
        let (tw, th) = if w <= limit && h <= limit {
            (w, h)
        } else {
            let s = limit as f64 / w.max(h) as f64;
            (
                ((w as f64 * s).round() as u32).clamp(1, limit),
                ((h as f64 * s).round() as u32).clamp(1, limit),
            )
        };

        let scaler = factory.CreateBitmapScaler().ok()?;
        let conv_src: IWICBitmapSource = if tw != w || th != h {
            scaler
                .Initialize(&source, tw, th, WICBitmapInterpolationModeFant)
                .ok()?;
            scaler.cast().ok()?
        } else {
            source
        };

        let converter = factory.CreateFormatConverter().ok()?;
        converter
            .Initialize(
                &conv_src,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .ok()?;

        let stride = tw.checked_mul(4)?;
        let len = (stride as usize).checked_mul(th as usize)?;
        let mut out = vec![0u8; len];
        converter.CopyPixels(std::ptr::null(), stride, &mut out).ok()?;
        Some((tw, th, out))
    }
}

/// Converts straight RGBA bytes into premultiplied BGRA bytes for Direct2D bitmaps.
pub fn rgba_to_pbgra(rgba: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(rgba.len());
    for px in rgba.as_chunks::<4>().0 {
        let a = px[3] as u32;
        let r = (px[0] as u32 * a + 127) / 255;
        let g = (px[1] as u32 * a + 127) / 255;
        let b = (px[2] as u32 * a + 127) / 255;
        out.push(b as u8);
        out.push(g as u8);
        out.push(r as u8);
        out.push(px[3]);
    }
    out
}

/// Converts premultiplied BGRA to straight RGBA for BMP/PNG diagnostic captures.
#[allow(dead_code)]
pub fn pbgra_to_rgba(pbgra: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(pbgra.len());
    for px in pbgra.as_chunks::<4>().0 {
        let a = px[3];
        if a == 0 {
            out.extend_from_slice(&[0, 0, 0, 0]);
        } else {
            let af = a as f32 / 255.0;
            let r = (px[2] as f32 / af).clamp(0.0, 255.0) as u8;
            let g = (px[1] as f32 / af).clamp(0.0, 255.0) as u8;
            let b = (px[0] as f32 / af).clamp(0.0, 255.0) as u8;
            out.extend_from_slice(&[r, g, b, a]);
        }
    }
    out
}
