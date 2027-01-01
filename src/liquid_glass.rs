use eframe::glow::{self, HasContext};
use egui::{PaintCallbackInfo, Rect};
use std::sync::{Arc, Mutex};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits,
    ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, SRCCOPY,
};
use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;

#[derive(Clone)]
pub struct BackdropFrame {
    pub width: u32,
    pub height: u32,
    pub rgba: Arc<[u8]>,
    pub version: u64,
    /// Fast sampled 64-bit FNV-1a fingerprint for skipping identical GPU uploads & blur passes.
    pub content_hash: u64,
    /// Physical screen coordinates covered by this backdrop image.
    /// Allows the shader to sample exact live desktop pixels during dragging
    /// and edge morphing with zero stretching or self-mirroring!
    pub screen_x: i32,
    pub screen_y: i32,
    pub screen_w: i32,
    pub screen_h: i32,
}

/// Computes a fast sampled 64-bit FNV-1a fingerprint across an RGBA/BGRA pixel buffer.
/// Samples up to ~1,024 evenly spaced pixels (< 0.02 ms) so unchanged frames skip GPU uploads
/// and separable blur FBO updates completely.
pub fn fast_frame_hash(rgba: &[u8], width: u32, height: u32) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    let mix = |hash: &mut u64, v: u64| {
        *hash ^= v;
        *hash = hash.wrapping_mul(0x100000001b3);
    };
    mix(&mut h, u64::from(width));
    mix(&mut h, u64::from(height));
    let px_count = (rgba.len() / 4).max(1);
    let step = (px_count / 1024).max(1);
    let mut i = 0usize;
    while i * 4 + 4 <= rgba.len() {
        let off = i * 4;
        let p = u32::from_ne_bytes([rgba[off], rgba[off + 1], rgba[off + 2], rgba[off + 3]]);
        mix(&mut h, u64::from(p));
        i += step;
    }
    if rgba.len() >= 4 {
        let tail = rgba.len() - 4;
        let p = u32::from_ne_bytes([rgba[tail], rgba[tail + 1], rgba[tail + 2], rgba[tail + 3]]);
        mix(&mut h, u64::from(p));
    }
    h
}

#[derive(Clone, Copy)]
pub struct GlassUniforms {
    pub rect: Rect,
    pub radius: f32,
    pub opacity: f32,
    pub time: f32,
    pub cursor_local: [f32; 2],
    pub cursor_active: f32,
    pub accent_rgb: [f32; 3],
    pub accent_strength: f32,
    pub ripple_origin: [f32; 2],
    pub ripple_progress: f32,
    pub snapped_center: f32,
    /// Normalized [offset_x, offset_y, scale_x, scale_y] mapping window UV -> backdrop UV.
    pub backdrop_subrect: [f32; 4],
    pub tint_rgb: [f32; 3],
    pub tint_amount: f32,
    pub frost: f32,
    pub is_light: f32,
    pub aurora: f32,
    pub acrylic: f32,
    pub eco_mode: f32,
    pub audio_level: f32,
    pub audio_beat: f32,
    pub audio_balance: f32,
    pub audio_color_a: [f32; 3],
    pub audio_color_b: [f32; 3],
    pub audio_custom_palette: f32,
}

const VERT_SRC: &str = r#"#version 330 core
out vec2 v_ndc;
void main() {
    vec2 pos = vec2(
        (gl_VertexID == 1) ? 3.0 : -1.0,
        (gl_VertexID == 2) ? 3.0 : -1.0
    );
    v_ndc = pos;
    gl_Position = vec4(pos, 0.0, 1.0);
}
"#;

const BLUR_VERT_SRC: &str = r#"#version 330 core
out vec2 v_uv;
void main() {
    vec2 pos = vec2(
        (gl_VertexID == 1) ? 3.0 : -1.0,
        (gl_VertexID == 2) ? 3.0 : -1.0
    );
    v_uv = pos * 0.5 + 0.5;
    gl_Position = vec4(pos, 0.0, 1.0);
}
"#;

const BLUR_FRAG_SRC: &str = r#"#version 330 core
in vec2 v_uv;
out vec4 fragColor;

uniform sampler2D u_src;
uniform vec2 u_texel_dir;

void main() {
    const vec2 UV_MIN = vec2(0.002);
    const vec2 UV_MAX = vec2(0.998);
    vec2 uv = clamp(v_uv, UV_MIN, UV_MAX);
    // Hardware bilinear 9-tap separable Gaussian in 5 texture fetches (zero sin/cos/exp!).
    vec2 o1 = u_texel_dir * 1.38461538;
    vec2 o2 = u_texel_dir * 3.23076923;
    vec3 acc = texture(u_src, uv).rgb * 0.22702703;
    acc += texture(u_src, clamp(uv + o1, UV_MIN, UV_MAX)).rgb * 0.31621622;
    acc += texture(u_src, clamp(uv - o1, UV_MIN, UV_MAX)).rgb * 0.31621622;
    acc += texture(u_src, clamp(uv + o2, UV_MIN, UV_MAX)).rgb * 0.07027027;
    acc += texture(u_src, clamp(uv - o2, UV_MIN, UV_MAX)).rgb * 0.07027027;
    fragColor = vec4(acc, 1.0);
}
"#;

const FRAG_SRC: &str = r#"#version 330 core
in vec2 v_ndc;
out vec4 fragColor;

uniform sampler2D u_backdrop;
uniform sampler2D u_blur_mid;
uniform sampler2D u_blur_far;
uniform float u_has_backdrop;
uniform float u_has_blur_fbo;
uniform vec2 u_resolution;     // Full viewport in logical px
uniform vec2 u_pill_center;    // Pill center in logical px (top-left origin)
uniform vec2 u_pill_half;      // Pill half-size in logical px
uniform float u_radius;        // Corner radius in logical px
uniform float u_opacity;       // [0..1]
uniform float u_time;          // Seconds
uniform vec2 u_cursor;         // Cursor position in logical px (top-left origin)
uniform float u_cursor_active; // [0..1]
uniform vec3 u_accent;         // Active neon/accent color [0..1]
uniform float u_accent_str;    // [0..1]
uniform vec2 u_ripple_origin;  // Launch ripple origin in logical px
uniform float u_ripple_prog;   // [0..1], 0 = off
uniform float u_snapped;       // 1.0 when snapped to horizontal center
uniform vec4 u_backdrop_sub;   // [offX, offY, scaleX, scaleY] window UV -> backdrop UV
uniform vec3 u_tint_color;     // User glass theme tint RGB [0..1]
uniform float u_tint_amount;   // [0..1] how strongly the tint colors the glass
uniform float u_frost;         // [0..1] frosted blur intensity
uniform float u_is_light;      // 1.0 for bright Frost glass
uniform float u_aurora;        // 1.0 for live iridescent Aurora wash
uniform float u_acrylic;       // 1.0 for clean Fluent Acrylic Frosted Glass mode (SDF-clipped)
uniform float u_eco_mode;      // 1.0 for Game Mode lightweight Eco Glass (skips blur fetches)
uniform float u_audio_level;   // [0..1+] smoothed audio reactive level
uniform float u_audio_beat;    // [0..1+] kick/transient beat bloom
uniform float u_audio_balance; // [-1..1] stereo L/R wave tilt
uniform vec3 u_audio_col_a;    // Primary beat light color [0..1]
uniform vec3 u_audio_col_b;    // Secondary beat light color [0..1]
uniform float u_audio_custom;  // 1.0 to use col_a/col_b gradient instead of rainbow Prism

float sdRoundRect(vec2 p, vec2 b, float r) {
    vec2 q = abs(p) - b + vec2(r);
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - r;
}

vec2 sdGrad(vec2 p, vec2 b, float r) {
    const float e = 1.0;
    float dx = sdRoundRect(p + vec2(e, 0.0), b, r) - sdRoundRect(p - vec2(e, 0.0), b, r);
    float dy = sdRoundRect(p + vec2(0.0, e), b, r) - sdRoundRect(p - vec2(0.0, e), b, r);
    vec2 g = vec2(dx, dy);
    float l = length(g);
    return (l > 0.0001) ? (g / l) : vec2(0.0, -1.0);
}

vec2 mapBackdropUv(vec2 uv) {
    // `dock.rs` already zeroes `u_backdrop_sub.zw` whenever the backdrop doesn't cover the panel.
    // Clamping smoothly inside `[0.002, 0.998]` prevents edge taps from streaking.
    return clamp(u_backdrop_sub.xy + uv * u_backdrop_sub.zw, vec2(0.002), vec2(0.998));
}

vec3 fallbackObsidian(vec2 uv) {
    return mix(vec3(0.06, 0.08, 0.14), vec3(0.11, 0.14, 0.22), 1.0 - uv.y);
}

vec3 sampleBackdrop(vec2 uv) {
    if (u_has_backdrop <= 0.5 || u_backdrop_sub.z <= 0.0001 || u_backdrop_sub.w <= 0.0001) {
        return fallbackObsidian(uv);
    }
    return texture(u_backdrop, mapBackdropUv(uv)).rgb;
}

// Fast cached separable-FBO frosted lookup (1-2 bilinear fetches per pixel, zero loops/trig!).
// Falls back to a lightweight 5-tap cross blur only if offscreen FBO creation failed.
vec3 sampleFrosted(vec2 uv, float blurAmount) {
    if (u_has_backdrop <= 0.5 || u_backdrop_sub.z <= 0.0001 || u_backdrop_sub.w <= 0.0001) {
        return fallbackObsidian(uv);
    }
    vec2 mapped = mapBackdropUv(uv);
    if (u_has_blur_fbo > 0.5) {
        float t = clamp(blurAmount, 0.0, 1.0);
        if (t >= 0.92) {
            return texture(u_blur_far, mapped).rgb;
        }
        if (t <= 0.08) {
            return texture(u_blur_mid, mapped).rgb;
        }
        return mix(
            texture(u_blur_mid, mapped).rgb,
            texture(u_blur_far, mapped).rgb,
            t
        );
    }
    // Software/no-FBO fallback: tiny 5-tap unrolled cross
    vec2 texel = (mix(6.0, 18.0, clamp(blurAmount, 0.0, 1.0)) / max(u_resolution, vec2(1.0))) * u_backdrop_sub.zw;
    vec3 acc = texture(u_backdrop, mapped).rgb * 0.28;
    acc += texture(u_backdrop, clamp(mapped + vec2(texel.x, 0.0), vec2(0.002), vec2(0.998))).rgb * 0.18;
    acc += texture(u_backdrop, clamp(mapped - vec2(texel.x, 0.0), vec2(0.002), vec2(0.998))).rgb * 0.18;
    acc += texture(u_backdrop, clamp(mapped + vec2(0.0, texel.y), vec2(0.002), vec2(0.998))).rgb * 0.18;
    acc += texture(u_backdrop, clamp(mapped - vec2(0.0, texel.y), vec2(0.002), vec2(0.998))).rgb * 0.18;
    return acc;
}

vec3 boostSaturation(vec3 col, float sat) {
    float luma = dot(col, vec3(0.2126, 0.7152, 0.0722));
    return clamp(mix(vec3(luma), col, sat), 0.0, 1.0);
}

vec3 auroraPalette(float t) {
    vec3 a = vec3(0.42, 0.58, 0.92);
    vec3 b = vec3(0.42, 0.36, 0.38);
    vec3 c = vec3(1.0, 1.0, 1.0);
    vec3 d = vec3(0.05, 0.34, 0.68);
    return clamp(a + b * cos(6.28318 * (c * t + d)), 0.0, 1.0);
}

// Smooth domain-warped 3-color flowing liquid palette:
// 1 = Aurora, 2 = Nebula (indigo/magenta/cyan), 3 = Sunset (coral/amber/plum),
// 4 = Oceanic (teal/cerulean/seafoam), 5 = Sakura (plum/rose/lavender)
vec3 flowPalette(float mode, float coord, float ny, float t) {
    float warp = 0.18 * sin(ny * 3.14159 + t * 0.62) + 0.14 * cos(coord * 4.5 - t * 0.44);
    float w1 = 0.5 + 0.5 * sin(6.28318 * (coord * 0.78 + t * 0.155 + warp));
    float w2 = 0.5 + 0.5 * sin(6.28318 * (coord * 0.62 - t * 0.118 + ny * 0.34 + 0.34));
    if (mode > 4.5) {
        vec3 c0 = vec3(0.42, 0.20, 0.54);
        vec3 c1 = vec3(0.96, 0.44, 0.70);
        vec3 c2 = vec3(0.76, 0.62, 0.98);
        return mix(mix(c0, c1, w1), c2, w2 * 0.62);
    } else if (mode > 3.5) {
        vec3 c0 = vec3(0.04, 0.44, 0.60);
        vec3 c1 = vec3(0.10, 0.76, 0.94);
        vec3 c2 = vec3(0.24, 0.94, 0.78);
        return mix(mix(c0, c1, w1), c2, w2 * 0.62);
    } else if (mode > 2.5) {
        vec3 c0 = vec3(0.98, 0.40, 0.38);
        vec3 c1 = vec3(1.00, 0.72, 0.24);
        vec3 c2 = vec3(0.68, 0.26, 0.74);
        return mix(mix(c0, c1, w1), c2, w2 * 0.58);
    } else if (mode > 1.5) {
        vec3 c0 = vec3(0.32, 0.20, 0.86);
        vec3 c1 = vec3(0.92, 0.28, 0.84);
        vec3 c2 = vec3(0.16, 0.84, 1.00);
        return mix(mix(c0, c1, w1), c2, w2 * 0.64);
    }
    return auroraPalette(t * 0.145 + coord * 0.68 + warp * 0.52);
}

float microHash(vec2 p) {
    vec3 p3 = fract(vec3(p.xyx) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}

void main() {
    vec2 uvTop = vec2(v_ndc.x * 0.5 + 0.5, 0.5 - v_ndc.y * 0.5);
    vec2 px = uvTop * u_resolution;
    vec2 p = px - u_pill_center;

    float d = sdRoundRect(p, u_pill_half, u_radius);
    // Screen-space derivative anti-aliasing keeps rounded end caps razor-smooth at every DPI scale.
    float aa = max(fwidth(d), 0.75);
    float fillMask = 1.0 - smoothstep(-aa, aa, d);

    // Grounded ambient drop shadow
    float dShadow = sdRoundRect(p - vec2(0.0, 5.0), u_pill_half + vec2(1.5), u_radius + 1.5);
    float shadow = (1.0 - smoothstep(-2.0, 24.0, dShadow)) * 0.46 * (1.0 - fillMask);
    vec3 shadowCol = vec3(0.01, 0.02, 0.06);

    // Subtle colored ambient glow outside the pill for active tint / launch halo / music pulse
    float audioEnergy = clamp(max(u_audio_level, u_audio_beat * 0.9), 0.0, 1.5);
    float coordNorm = clamp(
        (u_pill_half.x >= u_pill_half.y)
            ? ((p.x / max(u_pill_half.x, 1.0)) * 0.5 + 0.5)
            : ((p.y / max(u_pill_half.y, 1.0)) * 0.5 + 0.5),
        0.0,
        1.0
    );
    float isFlow = step(0.5, u_aurora);
    float themeGlowStr = max(u_accent_str, u_tint_amount * (0.28 + 0.26 * isFlow));
    vec3 themeGlowCol = (u_accent_str > 0.05) ? u_accent : u_tint_color;
    if (isFlow > 0.5 && u_accent_str <= 0.05) {
        float nyGlow = (p.y / max(u_pill_half.y, 1.0)) * 0.5 + 0.5;
        themeGlowCol = flowPalette(u_aurora, coordNorm, nyGlow, u_time);
    }
    vec3 audioCol = (u_audio_custom > 0.5)
        ? mix(u_audio_col_a, u_audio_col_b, 0.5 + 0.5 * sin(coordNorm * 3.14159 + u_time * 0.85 - u_audio_balance * 1.4))
        : auroraPalette(0.12 + coordNorm * 0.58 + u_time * 0.14 - u_audio_balance * 0.22);
    float audioWave = 1.0;
    if (audioEnergy > 0.004) {
        float stereoCenter = clamp(0.5 + u_audio_balance * 0.36, 0.14, 0.86);
        float wd = (coordNorm - stereoCenter) * 2.2;
        audioWave = 0.55 + 0.45 * exp(-wd * wd);
        themeGlowCol = mix(themeGlowCol, audioCol, clamp(audioEnergy * 0.78, 0.0, 0.94));
        themeGlowStr = max(themeGlowStr, audioEnergy * (0.52 + 0.34 * u_audio_beat) * audioWave);
    }

    float halo = 0.0;
    if (themeGlowStr > 0.005 && fillMask < 0.999) {
        float dHalo = max(d, 0.0);
        float falloff = (audioEnergy > 0.004) ? mix(0.115, 0.078, clamp(u_audio_beat, 0.0, 1.0)) : 0.13;
        float underBias = (audioEnergy > 0.004 && u_pill_half.x >= u_pill_half.y)
            ? mix(0.72, 1.25, smoothstep(-u_pill_half.y, u_pill_half.y, p.y))
            : 1.0;
        float gain = (audioEnergy > 0.004) ? ((0.52 + 0.44 * u_audio_beat) * underBias) : 0.48;
        halo = exp(-dHalo * falloff) * themeGlowStr * gain * (1.0 - fillMask);
    }

    vec3 outRgb = shadowCol * shadow + themeGlowCol * halo;
    float outA = clamp(shadow + halo * 0.72, 0.0, 1.0);

    if (fillMask <= 0.001 && outA <= 0.003) {
        discard;
    }

    if (fillMask > 0.001) {
        vec2 n = sdGrad(p, u_pill_half, u_radius);

        // Convex liquid bezel curve (algebraic multiply instead of expensive pow())
        float bevelW = clamp(min(u_pill_half.x, u_pill_half.y) * 0.64, 16.0, 30.0);
        float depth = clamp(-d / bevelW, 0.0, 1.0);
        float invDepth = 1.0 - depth;
        float invDepth2 = invDepth * invDepth;
        float rimCurve = invDepth2 * sqrt(max(invDepth, 0.0));

        // Snell lens magnification along the curved glass rim (disabled in Acrylic mode for flat Fluent blur)
        float lensStrength = (u_acrylic > 0.5) ? 0.0 : (rimCurve * 24.0);
        vec2 lensUv = (n * -lensStrength) / max(u_resolution, vec2(1.0));

        // Launch shockwave ripple
        vec2 rippleUv = vec2(0.0);
        float rippleGlow = 0.0;
        if (u_ripple_prog > 0.001 && u_ripple_prog < 1.0) {
            vec2 rVec = px - u_ripple_origin;
            float rDist = length(rVec);
            float rRadius = u_ripple_prog * max(u_pill_half.x, u_pill_half.y) * 2.25;
            float rt = (rDist - rRadius) / 22.0;
            float wave = exp(-rt * rt) * (1.0 - u_ripple_prog);
            vec2 rDir = (rDist > 0.5) ? (rVec / rDist) : vec2(0.0, 1.0);
            rippleUv = rDir * wave * 15.0 / max(u_resolution, vec2(1.0));
            rippleGlow = wave * 0.42;
        }

        // Chromatic dispersion (prism split) along the curved bezel (skipped in Acrylic & flat interior!)
        float dispPx = (u_acrylic > 0.5) ? 0.0 : (rimCurve * 3.6 + rippleGlow * 6.0);
        vec2 dispUv = (n * -dispPx) / max(u_resolution, vec2(1.0));

        vec3 refracted;
        if (u_eco_mode > 0.5) {
            refracted = (u_is_light > 0.5)
                ? vec3(0.84, 0.88, 0.94)
                : mix(vec3(0.06, 0.08, 0.14), vec3(0.11, 0.14, 0.21), 1.0 - uvTop.y);
        } else {
            // Acrylic uses uniform deep Fluent Gaussian blur across the whole pill;
            // Liquid Glass eases smoothly from medium rim blur to deep interior frost.
            float frostClamped = clamp(u_frost, 0.0, 1.0);
            float blurAmt = (u_acrylic > 0.5)
                ? mix(0.35, 1.0, frostClamped)
                : mix(frostClamped * 0.35, frostClamped, smoothstep(0.0, 0.72, depth));

            vec2 sampleUv = uvTop + lensUv + rippleUv;
            vec3 baseBlur = sampleFrosted(sampleUv, blurAmt);
            float dispBlend = (u_acrylic > 0.5) ? 0.0 : clamp(rimCurve * 0.95 + rippleGlow * 1.4, 0.0, 1.0);
            if (dispBlend > 0.04) {
                float rCh = mix(baseBlur.r, sampleBackdrop(sampleUv + dispUv).r, dispBlend * 0.72);
                float bCh = mix(baseBlur.b, sampleBackdrop(sampleUv - dispUv).b, dispBlend * 0.72);
                refracted = boostSaturation(vec3(rCh, baseBlur.g, bCh), 1.44);
            } else {
                refracted = boostSaturation(baseBlur, (u_acrylic > 0.5) ? 1.18 : 1.44);
            }
        }

        // Adaptive liquid tint + user color theme (or live Aurora shift!)
        float bgLuma = dot(refracted, vec3(0.2126, 0.7152, 0.0722));
        vec3 baseGlass = (u_acrylic > 0.5)
            ? mix(vec3(0.08, 0.10, 0.15), vec3(0.18, 0.21, 0.28), smoothstep(0.12, 0.85, bgLuma))
            : mix(vec3(0.06, 0.08, 0.14), vec3(0.16, 0.19, 0.28), smoothstep(0.15, 0.85, bgLuma));
        vec3 activeTint = u_tint_color;
        if (isFlow > 0.5 && u_eco_mode <= 0.5) {
            float nyFlow = (p.y / max(u_pill_half.y, 1.0)) * 0.5 + 0.5;
            activeTint = flowPalette(u_aurora, coordNorm, nyFlow, u_time);
        }
        vec3 targetTint = mix(baseGlass, activeTint, clamp(u_tint_amount * (0.95 + 0.18 * isFlow), 0.0, 1.0));
        float baseMix = (u_acrylic > 0.5)
            ? mix(0.46, 0.62, smoothstep(0.10, 0.85, bgLuma))
            : mix(0.28, 0.44, smoothstep(0.10, 0.85, bgLuma));
        if (u_is_light > 0.5) {
            // Calm smoked silver-blue frosted glass (zero blinding pure white!)
            targetTint = mix(vec3(0.46, 0.52, 0.62), activeTint, 0.36);
            baseMix = mix(0.32, 0.48, clamp(u_tint_amount, 0.0, 1.0));
        } else {
            float brightBgBoost = smoothstep(0.55, 0.95, bgLuma) * 0.24;
            baseMix = mix(baseMix, 0.72, u_tint_amount * 0.50) + brightBgBoost;
            if (isFlow > 0.5) {
                // Keep moving aesthetic colors clearly visible & lush on dark wallpapers.
                baseMix = max(baseMix, 0.50);
            }
        }
        if (u_eco_mode > 0.5) {
            baseMix = max(baseMix, 0.74);
        }
        vec3 glass = mix(refracted, targetTint, clamp(baseMix, 0.18, 0.84));

        // Top curved dome sheen
        float normY = clamp((p.y / max(u_pill_half.y, 1.0)) * 0.5 + 0.5, 0.0, 1.0);
        float sheenScale = (u_is_light > 0.5) ? 0.28 : ((u_acrylic > 0.5 || u_eco_mode > 0.5) ? 0.50 : 1.0);
        float topInv = max(1.0 - normY, 0.0);
        float topSheen = topInv * topInv * sqrt(topInv) * 0.15 * sheenScale;
        glass += mix(vec3(0.90, 0.95, 1.0), activeTint, 0.28 * u_tint_amount) * topSheen;

        // Subtle etched-glass / Acrylic satin micro-grain
        float micro = (microHash(gl_FragCoord.xy) - 0.5) * ((u_acrylic > 0.5) ? 0.012 : 0.016);
        glass += vec3(micro);

        // Cursor-tilted Fresnel specular rim + cool bounce
        float fresnel = invDepth2 * invDepth;
        vec2 cursorTilt = (u_cursor_active > 0.05)
            ? normalize((u_cursor - u_pill_center) / max(u_pill_half, vec2(1.0)) + vec2(-0.35, -0.94))
            : normalize(vec2(-0.35, -0.94));
        vec2 lightDir = normalize(mix(vec2(-0.35, -0.94), cursorTilt, 0.55));
        float kl = clamp(dot(n, lightDir) * 0.5 + 0.5, 0.0, 1.0);
        float keyLight = kl * sqrt(kl);
        float bounceLight = clamp(dot(n, -lightDir), 0.0, 1.0);

        // Inner optical caustic lip
        float ct = (d + 3.4) / 2.4;
        float caustic = exp(-ct * ct) * fillMask;
        vec3 causticCol = (u_accent_str > 0.05)
            ? mix(vec3(0.86, 0.94, 1.0), u_accent, u_accent_str * 0.7)
            : mix(vec3(0.88, 0.95, 1.0), activeTint, clamp(u_tint_amount * 1.15, 0.0, 0.9));
        glass += causticCol * caustic * 0.20;

        // Slow drifting specular prism glint
        float sweepPos = fract(u_time * 0.085);
        float st = (coordNorm - sweepPos) * 5.0;
        float sweep = exp(-st * st) * fresnel * 0.38;
        vec3 prismGlint = (isFlow > 0.5)
            ? activeTint
            : mix(vec3(0.68, 0.90, 1.0), vec3(0.96, 0.72, 1.0), coordNorm);

        // Cursor-following glare pool
        float cDist = length(px - u_cursor);
        float c1 = cDist / 96.0;
        float c2 = cDist / 116.0;
        float cGlare = (u_cursor_active > 0.005) ? (exp(-c1 * c1) * u_cursor_active) : 0.0;
        glass += mix(vec3(0.84, 0.92, 1.0), activeTint, 0.3 * u_tint_amount) * cGlare * 0.16;
        float cRim = (u_cursor_active > 0.005) ? (exp(-c2 * c2) * u_cursor_active * fresnel * 0.52) : 0.0;

        // Feather the outer specular rim cleanly inside the boundary so bright white highlights
        // never slam directly into the alpha cutoff pixel on curved caps.
        float outerEdge = smoothstep(-2.4, -0.9, d) * (1.0 - smoothstep(-0.9, 0.0, d));
        vec3 softSpecCol = mix(vec3(1.0), vec3(0.84, 0.89, 0.96), u_is_light * 0.72);
        vec3 rimCol = softSpecCol * (fresnel * (0.24 + 0.42 * keyLight) + cRim)
                    + mix(vec3(0.55, 0.78, 1.0), activeTint, 0.55 * u_tint_amount) * (fresnel * bounceLight * 0.28)
                    + prismGlint * sweep;

        vec3 edgeTint = mix(vec3(0.92, 0.96, 1.0), activeTint, clamp(u_tint_amount * 0.85 + isFlow * 0.35, 0.0, 0.85));
        if (u_accent_str > 0.02) {
            edgeTint = mix(edgeTint, u_accent, u_accent_str * 0.88);
        } else if (u_snapped > 0.5) {
            edgeTint = mix(edgeTint, vec3(0.22, 0.74, 0.98), 0.85);
        }

        glass += rimCol * 0.78;
        if (audioEnergy > 0.004) {
            // Aesthetic "Split-Comet Liquid Filament" beat effect (zero jumping/resizing!):
            // - Twin white-hot comet crests shoot smoothly from the center out along the curved glass lips on every kick
            // - Flowing dual-tone plasma ribbon breathes along the bevel in your chosen beat color palette
            // - Soft desktop under-glow kisses the wallpaper without muddying icons
            float ecoScale = (u_eco_mode > 0.5) ? 0.55 : 1.0;
            float beatPulse = clamp(u_audio_beat, 0.0, 1.35);
            float centerDist = abs(coordNorm * 2.0 - 1.0);
            float cometPos = clamp(1.0 - beatPulse * 0.92, 0.0, 1.0);
            float ct_head = (centerDist - cometPos) * 5.2;
            float cometHead = exp(-ct_head * ct_head) * beatPulse;
            float ct_tail = (centerDist - cometPos) * 2.4;
            float cometTail = exp(-ct_tail * ct_tail) * beatPulse * 0.65;

            float wavePhase = 0.5 + 0.5 * sin(coordNorm * 4.2 + u_time * 1.15 - u_audio_balance * 1.8);
            vec3 flowCol = (u_audio_custom > 0.5)
                ? mix(u_audio_col_a, u_audio_col_b, wavePhase)
                : mix(
                    auroraPalette(coordNorm * 0.72 + u_time * 0.12),
                    auroraPalette(0.45 + coordNorm * 0.65 - u_time * 0.09),
                    0.5 + 0.5 * u_audio_balance
                );
            vec3 cometCol = mix(flowCol, vec3(0.97, 0.98, 1.0), cometHead * 0.58);

            // Razor-crisp optical filament hugging the glass bevel (1.5..4px)
            float filament = smoothstep(-4.2, -0.35, d) * fillMask;
            float lipFocus = mix(0.72, 1.0, smoothstep(0.20, 0.98, abs(n.y)));
            float baseBreath = clamp(u_audio_level * 0.52 + cometTail * 0.85, 0.0, 1.35);

            float rimGlow = (filament * (0.44 * baseBreath * audioWave + 1.15 * cometHead) * lipFocus
                + outerEdge * (0.60 * baseBreath + 1.25 * cometHead)
                + caustic * (0.36 * baseBreath + 0.72 * cometHead)) * ecoScale;

            glass += cometCol * rimGlow * 0.82;
            // Subtle silk under-glow strictly at the very bottom glass edge (never covers icons)
            float subEdge = (u_pill_half.x >= u_pill_half.y) ? smoothstep(0.55, 1.0, normY) : smoothstep(0.55, 1.0, abs(p.x / max(u_pill_half.x, 1.0)));
            glass += flowCol * subEdge * fillMask * (u_audio_level * 0.055 + cometHead * 0.18) * ecoScale;
            edgeTint = mix(edgeTint, cometCol, clamp((baseBreath * 0.58 + cometHead * 0.92) * audioWave, 0.0, 0.98));
        }
        glass = mix(glass, edgeTint, outerEdge * mix(0.50, 0.95, max(max(u_accent_str, u_snapped), audioEnergy * 0.82)));
        glass += u_accent * (rippleGlow + u_accent_str * 0.16 * fresnel);

        vec3 premulGlass = clamp(glass, 0.0, 1.0);
        outRgb = outRgb * (1.0 - fillMask) + premulGlass * fillMask;
        outA = mix(outA, 1.0, fillMask);
    }

    float finalA = clamp(outA * u_opacity, 0.0, 1.0);
    fragColor = vec4(outRgb * u_opacity, finalA);
}
"#;

struct BlurTier {
    w: i32,
    h: i32,
    tex_tmp: glow::Texture,
    fbo_tmp: glow::Framebuffer,
    tex_out: glow::Texture,
    fbo_out: glow::Framebuffer,
}

pub struct LiquidGlassRenderer {
    program: glow::Program,
    blur_program: Option<glow::Program>,
    blur_u_src: Option<glow::UniformLocation>,
    blur_u_dir: Option<glow::UniformLocation>,
    vao: glow::VertexArray,
    backdrop_tex: glow::Texture,
    blur_mid: Option<BlurTier>,
    blur_far: Option<BlurTier>,
    blur_ready: bool,
    uploaded_version: u64,
    uploaded_hash: u64,
    uploaded_size: (u32, u32),
    has_backdrop: bool,
    u_backdrop: Option<glow::UniformLocation>,
    u_blur_mid: Option<glow::UniformLocation>,
    u_blur_far: Option<glow::UniformLocation>,
    u_has_backdrop: Option<glow::UniformLocation>,
    u_has_blur_fbo: Option<glow::UniformLocation>,
    u_resolution: Option<glow::UniformLocation>,
    u_pill_center: Option<glow::UniformLocation>,
    u_pill_half: Option<glow::UniformLocation>,
    u_radius: Option<glow::UniformLocation>,
    u_opacity: Option<glow::UniformLocation>,
    u_time: Option<glow::UniformLocation>,
    u_cursor: Option<glow::UniformLocation>,
    u_cursor_active: Option<glow::UniformLocation>,
    u_accent: Option<glow::UniformLocation>,
    u_accent_str: Option<glow::UniformLocation>,
    u_ripple_origin: Option<glow::UniformLocation>,
    u_ripple_prog: Option<glow::UniformLocation>,
    u_snapped: Option<glow::UniformLocation>,
    u_backdrop_sub: Option<glow::UniformLocation>,
    u_tint_color: Option<glow::UniformLocation>,
    u_tint_amount: Option<glow::UniformLocation>,
    u_frost: Option<glow::UniformLocation>,
    u_is_light: Option<glow::UniformLocation>,
    u_aurora: Option<glow::UniformLocation>,
    u_acrylic: Option<glow::UniformLocation>,
    u_eco_mode: Option<glow::UniformLocation>,
    u_audio_level: Option<glow::UniformLocation>,
    u_audio_beat: Option<glow::UniformLocation>,
    u_audio_balance: Option<glow::UniformLocation>,
    u_audio_col_a: Option<glow::UniformLocation>,
    u_audio_col_b: Option<glow::UniformLocation>,
    u_audio_custom: Option<glow::UniformLocation>,
}

unsafe fn create_linear_texture(gl: &glow::Context) -> Option<glow::Texture> {
    let tex = gl.create_texture().ok()?;
    gl.bind_texture(glow::TEXTURE_2D, Some(tex));
    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
    gl.bind_texture(glow::TEXTURE_2D, None);
    Some(tex)
}

unsafe fn ensure_blur_tier(
    gl: &glow::Context,
    slot: &mut Option<BlurTier>,
    w: i32,
    h: i32,
) -> bool {
    let w = w.max(1);
    let h = h.max(1);
    if let Some(ref tier) = slot {
        if tier.w == w && tier.h == h {
            return true;
        }
    }
    if let Some(old) = slot.take() {
        gl.delete_framebuffer(old.fbo_tmp);
        gl.delete_framebuffer(old.fbo_out);
        gl.delete_texture(old.tex_tmp);
        gl.delete_texture(old.tex_out);
    }
    let Some(tex_tmp) = create_linear_texture(gl) else {
        return false;
    };
    let Some(tex_out) = create_linear_texture(gl) else {
        gl.delete_texture(tex_tmp);
        return false;
    };
    let (Ok(fbo_tmp), Ok(fbo_out)) = (gl.create_framebuffer(), gl.create_framebuffer()) else {
        gl.delete_texture(tex_tmp);
        gl.delete_texture(tex_out);
        return false;
    };

    for (tex, fbo) in [(tex_tmp, fbo_tmp), (tex_out, fbo_out)] {
        gl.bind_texture(glow::TEXTURE_2D, Some(tex));
        gl.tex_image_2d(
            glow::TEXTURE_2D,
            0,
            glow::RGBA8 as i32,
            w,
            h,
            0,
            glow::RGBA,
            glow::UNSIGNED_BYTE,
            glow::PixelUnpackData::Slice(None),
        );
        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
        gl.framebuffer_texture_2d(
            glow::FRAMEBUFFER,
            glow::COLOR_ATTACHMENT0,
            glow::TEXTURE_2D,
            Some(tex),
            0,
        );
        if gl.check_framebuffer_status(glow::FRAMEBUFFER) != glow::FRAMEBUFFER_COMPLETE {
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            gl.bind_texture(glow::TEXTURE_2D, None);
            gl.delete_framebuffer(fbo_tmp);
            gl.delete_framebuffer(fbo_out);
            gl.delete_texture(tex_tmp);
            gl.delete_texture(tex_out);
            return false;
        }
    }
    gl.bind_framebuffer(glow::FRAMEBUFFER, None);
    gl.bind_texture(glow::TEXTURE_2D, None);
    *slot = Some(BlurTier {
        w,
        h,
        tex_tmp,
        fbo_tmp,
        tex_out,
        fbo_out,
    });
    true
}

impl LiquidGlassRenderer {
    pub fn new(gl: &glow::Context) -> Option<Self> {
        unsafe {
            let program = gl.create_program().ok()?;
            let vert = compile_shader(gl, glow::VERTEX_SHADER, VERT_SRC)?;
            let frag = compile_shader(gl, glow::FRAGMENT_SHADER, FRAG_SRC)?;
            gl.attach_shader(program, vert);
            gl.attach_shader(program, frag);
            gl.link_program(program);
            gl.delete_shader(vert);
            gl.delete_shader(frag);

            if !gl.get_program_link_status(program) {
                gl.delete_program(program);
                return None;
            }

            // Optional separable blur FBO program (gracefully falls back to inline cross blur if unavailable)
            let blur_program = (|| -> Option<glow::Program> {
                let bp = gl.create_program().ok()?;
                let bv = compile_shader(gl, glow::VERTEX_SHADER, BLUR_VERT_SRC)?;
                let bf = compile_shader(gl, glow::FRAGMENT_SHADER, BLUR_FRAG_SRC)?;
                gl.attach_shader(bp, bv);
                gl.attach_shader(bp, bf);
                gl.link_program(bp);
                gl.delete_shader(bv);
                gl.delete_shader(bf);
                if !gl.get_program_link_status(bp) {
                    gl.delete_program(bp);
                    return None;
                }
                Some(bp)
            })();
            let blur_u_src = blur_program
                .as_ref()
                .and_then(|bp| gl.get_uniform_location(*bp, "u_src"));
            let blur_u_dir = blur_program
                .as_ref()
                .and_then(|bp| gl.get_uniform_location(*bp, "u_texel_dir"));

            let vao = gl.create_vertex_array().ok()?;
            let backdrop_tex = create_linear_texture(gl)?;

            Some(Self {
                u_backdrop: gl.get_uniform_location(program, "u_backdrop"),
                u_blur_mid: gl.get_uniform_location(program, "u_blur_mid"),
                u_blur_far: gl.get_uniform_location(program, "u_blur_far"),
                u_has_backdrop: gl.get_uniform_location(program, "u_has_backdrop"),
                u_has_blur_fbo: gl.get_uniform_location(program, "u_has_blur_fbo"),
                u_resolution: gl.get_uniform_location(program, "u_resolution"),
                u_pill_center: gl.get_uniform_location(program, "u_pill_center"),
                u_pill_half: gl.get_uniform_location(program, "u_pill_half"),
                u_radius: gl.get_uniform_location(program, "u_radius"),
                u_opacity: gl.get_uniform_location(program, "u_opacity"),
                u_time: gl.get_uniform_location(program, "u_time"),
                u_cursor: gl.get_uniform_location(program, "u_cursor"),
                u_cursor_active: gl.get_uniform_location(program, "u_cursor_active"),
                u_accent: gl.get_uniform_location(program, "u_accent"),
                u_accent_str: gl.get_uniform_location(program, "u_accent_str"),
                u_ripple_origin: gl.get_uniform_location(program, "u_ripple_origin"),
                u_ripple_prog: gl.get_uniform_location(program, "u_ripple_prog"),
                u_snapped: gl.get_uniform_location(program, "u_snapped"),
                u_backdrop_sub: gl.get_uniform_location(program, "u_backdrop_sub"),
                u_tint_color: gl.get_uniform_location(program, "u_tint_color"),
                u_tint_amount: gl.get_uniform_location(program, "u_tint_amount"),
                u_frost: gl.get_uniform_location(program, "u_frost"),
                u_is_light: gl.get_uniform_location(program, "u_is_light"),
                u_aurora: gl.get_uniform_location(program, "u_aurora"),
                u_acrylic: gl.get_uniform_location(program, "u_acrylic"),
                u_eco_mode: gl.get_uniform_location(program, "u_eco_mode"),
                u_audio_level: gl.get_uniform_location(program, "u_audio_level"),
                u_audio_beat: gl.get_uniform_location(program, "u_audio_beat"),
                u_audio_balance: gl.get_uniform_location(program, "u_audio_balance"),
                u_audio_col_a: gl.get_uniform_location(program, "u_audio_col_a"),
                u_audio_col_b: gl.get_uniform_location(program, "u_audio_col_b"),
                u_audio_custom: gl.get_uniform_location(program, "u_audio_custom"),
                program,
                blur_program,
                blur_u_src,
                blur_u_dir,
                vao,
                backdrop_tex,
                blur_mid: None,
                blur_far: None,
                blur_ready: false,
                uploaded_version: 0,
                uploaded_hash: 0,
                uploaded_size: (0, 0),
                has_backdrop: false,
            })
        }
    }

    unsafe fn rebuild_blur_cache(&mut self, gl: &glow::Context, src_w: u32, src_h: u32) {
        let Some(blur_prog) = self.blur_program else {
            self.blur_ready = false;
            return;
        };
        let mid_w = src_w.div_ceil(2).max(1) as i32;
        let mid_h = src_h.div_ceil(2).max(1) as i32;
        let far_w = src_w.div_ceil(4).max(1) as i32;
        let far_h = src_h.div_ceil(4).max(1) as i32;

        // Save caller GL state so egui_glow compositing is untouched
        let prev_fbo_id = gl.get_parameter_i32(glow::FRAMEBUFFER_BINDING);
        let prev_fbo = std::num::NonZeroU32::new(prev_fbo_id.max(0) as u32)
            .map(glow::NativeFramebuffer);
        let mut prev_vp = [0i32; 4];
        let mut prev_sc = [0i32; 4];
        gl.get_parameter_i32_slice(glow::VIEWPORT, &mut prev_vp);
        gl.get_parameter_i32_slice(glow::SCISSOR_BOX, &mut prev_sc);
        let was_scissor = gl.is_enabled(glow::SCISSOR_TEST);
        let was_blend = gl.is_enabled(glow::BLEND);

        let mid_ok = ensure_blur_tier(gl, &mut self.blur_mid, mid_w, mid_h);
        let far_ok = mid_ok && ensure_blur_tier(gl, &mut self.blur_far, far_w, far_h);
        if !far_ok {
            self.blur_ready = false;
            gl.bind_framebuffer(glow::FRAMEBUFFER, prev_fbo);
            gl.viewport(prev_vp[0], prev_vp[1], prev_vp[2], prev_vp[3]);
            return;
        }

        gl.disable(glow::SCISSOR_TEST);
        gl.disable(glow::BLEND);
        gl.use_program(Some(blur_prog));
        gl.uniform_1_i32(self.blur_u_src.as_ref(), 0);
        gl.active_texture(glow::TEXTURE0);
        gl.bind_vertex_array(Some(self.vao));

        if let (Some(ref mid), Some(ref far)) = (&self.blur_mid, &self.blur_far) {
            // Tier 1 (half-res): 1x separable H+V bilinear 9-tap Gaussian
            gl.viewport(0, 0, mid.w, mid.h);
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(mid.fbo_tmp));
            gl.bind_texture(glow::TEXTURE_2D, Some(self.backdrop_tex));
            gl.uniform_2_f32(self.blur_u_dir.as_ref(), 1.0 / mid.w as f32, 0.0);
            gl.draw_arrays(glow::TRIANGLES, 0, 3);

            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(mid.fbo_out));
            gl.bind_texture(glow::TEXTURE_2D, Some(mid.tex_tmp));
            gl.uniform_2_f32(self.blur_u_dir.as_ref(), 0.0, 1.0 / mid.h as f32);
            gl.draw_arrays(glow::TRIANGLES, 0, 3);

            // Tier 2 (quarter-res): 2x separable H+V bilinear 9-tap Gaussian (silky Fluent Acrylic!)
            gl.viewport(0, 0, far.w, far.h);
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(far.fbo_tmp));
            gl.bind_texture(glow::TEXTURE_2D, Some(mid.tex_out));
            gl.uniform_2_f32(self.blur_u_dir.as_ref(), 1.0 / far.w as f32, 0.0);
            gl.draw_arrays(glow::TRIANGLES, 0, 3);

            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(far.fbo_out));
            gl.bind_texture(glow::TEXTURE_2D, Some(far.tex_tmp));
            gl.uniform_2_f32(self.blur_u_dir.as_ref(), 0.0, 1.0 / far.h as f32);
            gl.draw_arrays(glow::TRIANGLES, 0, 3);

            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(far.fbo_tmp));
            gl.bind_texture(glow::TEXTURE_2D, Some(far.tex_out));
            gl.uniform_2_f32(self.blur_u_dir.as_ref(), 1.25 / far.w as f32, 0.0);
            gl.draw_arrays(glow::TRIANGLES, 0, 3);

            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(far.fbo_out));
            gl.bind_texture(glow::TEXTURE_2D, Some(far.tex_tmp));
            gl.uniform_2_f32(self.blur_u_dir.as_ref(), 0.0, 1.25 / far.h as f32);
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            self.blur_ready = true;
        }

        gl.bind_vertex_array(None);
        gl.bind_texture(glow::TEXTURE_2D, None);
        gl.use_program(None);
        gl.bind_framebuffer(glow::FRAMEBUFFER, prev_fbo);
        gl.viewport(prev_vp[0], prev_vp[1], prev_vp[2], prev_vp[3]);
        gl.scissor(prev_sc[0], prev_sc[1], prev_sc[2], prev_sc[3]);
        if was_scissor {
            gl.enable(glow::SCISSOR_TEST);
        }
        if was_blend {
            gl.enable(glow::BLEND);
        }
    }

    pub fn paint(
        &mut self,
        gl: &glow::Context,
        info: &PaintCallbackInfo,
        uniforms: &GlassUniforms,
        backdrop_slot: &Arc<Mutex<Option<BackdropFrame>>>,
    ) {
        let mut uploaded_now = false;
        let mut frame_size = (0u32, 0u32);
        if let Ok(guard) = backdrop_slot.lock() {
            if let Some(ref frame) = *guard {
                if frame.version != self.uploaded_version && frame.width > 0 && frame.height > 0 {
                    let new_size = (frame.width, frame.height);
                    let same_content = self.has_backdrop
                        && self.uploaded_size == new_size
                        && frame.content_hash != 0
                        && frame.content_hash == self.uploaded_hash;
                    if !same_content {
                        unsafe {
                            gl.bind_texture(glow::TEXTURE_2D, Some(self.backdrop_tex));
                            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
                            if self.has_backdrop && self.uploaded_size == new_size {
                                gl.tex_sub_image_2d(
                                    glow::TEXTURE_2D,
                                    0,
                                    0,
                                    0,
                                    frame.width as i32,
                                    frame.height as i32,
                                    glow::RGBA,
                                    glow::UNSIGNED_BYTE,
                                    glow::PixelUnpackData::Slice(Some(&frame.rgba)),
                                );
                            } else {
                                gl.tex_image_2d(
                                    glow::TEXTURE_2D,
                                    0,
                                    glow::RGBA8 as i32,
                                    frame.width as i32,
                                    frame.height as i32,
                                    0,
                                    glow::RGBA,
                                    glow::UNSIGNED_BYTE,
                                    glow::PixelUnpackData::Slice(Some(&frame.rgba)),
                                );
                                self.uploaded_size = new_size;
                            }
                            gl.bind_texture(glow::TEXTURE_2D, None);
                        }
                        self.uploaded_hash = frame.content_hash;
                        self.has_backdrop = true;
                        uploaded_now = true;
                        frame_size = new_size;
                    }
                    self.uploaded_version = frame.version;
                }
            }
        }
        if uploaded_now || (self.has_backdrop && !self.blur_ready && self.blur_program.is_some()) {
            let (bw, bh) = if uploaded_now { frame_size } else { self.uploaded_size };
            unsafe {
                self.rebuild_blur_cache(gl, bw, bh);
            }
        }

        let res_w = info.viewport.width();
        let res_h = info.viewport.height();
        let vp = info.viewport_in_pixels();
        let ppp = info.pixels_per_point;
        let pad = if uniforms.audio_level > 0.01 || uniforms.audio_beat > 0.01 {
            46.0
        } else {
            32.0
        };
        let raw_x = vp.left_px + ((uniforms.rect.min.x - pad) * ppp).floor().max(0.0) as i32;
        let raw_w = ((uniforms.rect.width() + pad * 2.0) * ppp).ceil().max(1.0) as i32;
        let clip_top_px = ((uniforms.rect.min.y - pad) * ppp).floor().max(0.0);
        let raw_h = ((uniforms.rect.height() + pad * 2.0) * ppp).ceil().max(1.0);
        let raw_y = vp.from_bottom_px + (vp.height_px as f32 - clip_top_px - raw_h).floor().max(0.0) as i32;
        // Clamp strictly to viewport bounds to avoid driver over-rasterization near screen edges
        let vp_right = vp.left_px + vp.width_px;
        let vp_top = vp.from_bottom_px + vp.height_px;
        let clip_x = raw_x.clamp(vp.left_px, vp_right);
        let clip_y = raw_y.clamp(vp.from_bottom_px, vp_top);
        let clip_w = (raw_x + raw_w).min(vp_right).saturating_sub(clip_x).max(1);
        let clip_h = (raw_y + raw_h as i32).min(vp_top).saturating_sub(clip_y).max(1);

        unsafe {
            gl.enable(glow::SCISSOR_TEST);
            gl.scissor(clip_x, clip_y, clip_w, clip_h);
            gl.use_program(Some(self.program));
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.backdrop_tex));
            gl.uniform_1_i32(self.u_backdrop.as_ref(), 0);
            let use_blur_fbo = if let (true, Some(ref mid), Some(ref far)) =
                (self.blur_ready, &self.blur_mid, &self.blur_far)
            {
                gl.active_texture(glow::TEXTURE1);
                gl.bind_texture(glow::TEXTURE_2D, Some(mid.tex_out));
                gl.uniform_1_i32(self.u_blur_mid.as_ref(), 1);
                gl.active_texture(glow::TEXTURE2);
                gl.bind_texture(glow::TEXTURE_2D, Some(far.tex_out));
                gl.uniform_1_i32(self.u_blur_far.as_ref(), 2);
                gl.active_texture(glow::TEXTURE0);
                true
            } else {
                false
            };
            gl.uniform_1_f32(
                self.u_has_backdrop.as_ref(),
                if self.has_backdrop { 1.0 } else { 0.0 },
            );
            gl.uniform_1_f32(
                self.u_has_blur_fbo.as_ref(),
                if use_blur_fbo { 1.0 } else { 0.0 },
            );
            gl.uniform_2_f32(self.u_resolution.as_ref(), res_w, res_h);
            gl.uniform_2_f32(
                self.u_pill_center.as_ref(),
                uniforms.rect.center().x,
                uniforms.rect.center().y,
            );
            gl.uniform_2_f32(
                self.u_pill_half.as_ref(),
                uniforms.rect.width() * 0.5,
                uniforms.rect.height() * 0.5,
            );
            gl.uniform_1_f32(self.u_radius.as_ref(), uniforms.radius);
            gl.uniform_1_f32(self.u_opacity.as_ref(), uniforms.opacity);
            gl.uniform_1_f32(self.u_time.as_ref(), uniforms.time);
            gl.uniform_2_f32(
                self.u_cursor.as_ref(),
                uniforms.cursor_local[0],
                uniforms.cursor_local[1],
            );
            gl.uniform_1_f32(self.u_cursor_active.as_ref(), uniforms.cursor_active);
            gl.uniform_3_f32(
                self.u_accent.as_ref(),
                uniforms.accent_rgb[0],
                uniforms.accent_rgb[1],
                uniforms.accent_rgb[2],
            );
            gl.uniform_1_f32(self.u_accent_str.as_ref(), uniforms.accent_strength);
            gl.uniform_2_f32(
                self.u_ripple_origin.as_ref(),
                uniforms.ripple_origin[0],
                uniforms.ripple_origin[1],
            );
            gl.uniform_1_f32(self.u_ripple_prog.as_ref(), uniforms.ripple_progress);
            gl.uniform_1_f32(self.u_snapped.as_ref(), uniforms.snapped_center);
            gl.uniform_4_f32(
                self.u_backdrop_sub.as_ref(),
                uniforms.backdrop_subrect[0],
                uniforms.backdrop_subrect[1],
                uniforms.backdrop_subrect[2],
                uniforms.backdrop_subrect[3],
            );
            gl.uniform_3_f32(
                self.u_tint_color.as_ref(),
                uniforms.tint_rgb[0],
                uniforms.tint_rgb[1],
                uniforms.tint_rgb[2],
            );
            gl.uniform_1_f32(self.u_tint_amount.as_ref(), uniforms.tint_amount);
            gl.uniform_1_f32(self.u_frost.as_ref(), uniforms.frost);
            gl.uniform_1_f32(self.u_is_light.as_ref(), uniforms.is_light);
            gl.uniform_1_f32(self.u_aurora.as_ref(), uniforms.aurora);
            gl.uniform_1_f32(self.u_acrylic.as_ref(), uniforms.acrylic);
            gl.uniform_1_f32(self.u_eco_mode.as_ref(), uniforms.eco_mode);
            gl.uniform_1_f32(self.u_audio_level.as_ref(), uniforms.audio_level);
            gl.uniform_1_f32(self.u_audio_beat.as_ref(), uniforms.audio_beat);
            gl.uniform_1_f32(self.u_audio_balance.as_ref(), uniforms.audio_balance);
            gl.uniform_3_f32(
                self.u_audio_col_a.as_ref(),
                uniforms.audio_color_a[0],
                uniforms.audio_color_a[1],
                uniforms.audio_color_a[2],
            );
            gl.uniform_3_f32(
                self.u_audio_col_b.as_ref(),
                uniforms.audio_color_b[0],
                uniforms.audio_color_b[1],
                uniforms.audio_color_b[2],
            );
            gl.uniform_1_f32(self.u_audio_custom.as_ref(), uniforms.audio_custom_palette);

            gl.bind_vertex_array(Some(self.vao));
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            gl.bind_vertex_array(None);
            if use_blur_fbo {
                gl.active_texture(glow::TEXTURE2);
                gl.bind_texture(glow::TEXTURE_2D, None);
                gl.active_texture(glow::TEXTURE1);
                gl.bind_texture(glow::TEXTURE_2D, None);
                gl.active_texture(glow::TEXTURE0);
            }
            gl.bind_texture(glow::TEXTURE_2D, None);
            gl.use_program(None);
            gl.disable(glow::SCISSOR_TEST);
        }
    }
}

unsafe fn compile_shader(
    gl: &glow::Context,
    shader_type: u32,
    src: &str,
) -> Option<glow::Shader> {
    let shader = gl.create_shader(shader_type).ok()?;
    gl.shader_source(shader, src);
    gl.compile_shader(shader);
    if !gl.get_shader_compile_status(shader) {
        gl.delete_shader(shader);
        return None;
    }
    Some(shader)
}

/// Captures the exact physical screen rectangle via GDI BitBlt.
pub fn capture_screen_rect_rgba(x: i32, y: i32, width: i32, height: i32, version: u64) -> Option<BackdropFrame> {
    if width <= 0 || height <= 0 || width > 4096 || height > 2560 {
        return None;
    }
    unsafe {
        let screen_dc = GetDC(None);
        if screen_dc.0.is_null() {
            return None;
        }
        let mem_dc = CreateCompatibleDC(screen_dc);
        if mem_dc.0.is_null() {
            ReleaseDC(None, screen_dc);
            return None;
        }
        let bmp = CreateCompatibleBitmap(screen_dc, width, height);
        if bmp.0.is_null() {
            let _ = DeleteDC(mem_dc);
            ReleaseDC(None, screen_dc);
            return None;
        }
        let old = SelectObject(mem_dc, bmp);
        let blt_ok = BitBlt(mem_dc, 0, 0, width, height, screen_dc, x, y, SRCCOPY).is_ok();

        let mut rgba = Vec::new();
        if blt_ok {
            let mut bmi = BITMAPINFO::default();
            bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biWidth = width;
            bmi.bmiHeader.biHeight = -height;
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            bmi.bmiHeader.biCompression = BI_RGB.0;

            let mut bgra = vec![0u8; (width * height * 4) as usize];
            let rows = GetDIBits(
                mem_dc,
                bmp,
                0,
                height as u32,
                Some(bgra.as_mut_ptr().cast()),
                &mut bmi,
                DIB_RGB_COLORS,
            );
            if rows > 0 {
                for chunk in bgra.as_chunks_mut::<4>().0 {
                    chunk.swap(0, 2);
                    chunk[3] = 255;
                }
                rgba = bgra;
            }
        }

        SelectObject(mem_dc, old);
        let _ = DeleteObject(bmp);
        let _ = DeleteDC(mem_dc);
        ReleaseDC(None, screen_dc);

        if rgba.is_empty() {
            return None;
        }
        let content_hash = fast_frame_hash(&rgba, width as u32, height as u32);
        Some(BackdropFrame {
            width: width as u32,
            height: height as u32,
            rgba: Arc::from(rgba),
            version,
            content_hash,
            screen_x: x,
            screen_y: y,
            screen_w: width,
            screen_h: height,
        })
    }
}

/// Renders an underlying application window (e.g. Chrome/Brave/Discord tab behind the dock)
/// directly via Win32 `PrintWindow(PW_RENDERFULLCONTENT)` — WITHOUT PrismDeck on top of it,
/// WITHOUT hiding PrismDeck, and while keeping `WDA_NONE` stream visibility!
/// Returns only the cropped sub-region intersecting `target_rc` `(left, top, right, bottom)`.
pub fn capture_window_region_rgba(
    under_hwnd_raw: isize,
    target_rc: (i32, i32, i32, i32),
    version: u64,
    base_monitor: Option<&BackdropFrame>,
) -> Option<BackdropFrame> {
    if under_hwnd_raw == 0 {
        return None;
    }
    let out_w = (target_rc.2 - target_rc.0).max(0);
    let out_h = (target_rc.3 - target_rc.1).max(0);
    if out_w <= 0 || out_h <= 0 || out_w > 4096 || out_h > 2560 {
        return None;
    }

    unsafe {
        let under_hwnd = HWND(under_hwnd_raw as *mut core::ffi::c_void);
        let mut wrc = RECT::default();
        if GetWindowRect(under_hwnd, &mut wrc).is_err() {
            return None;
        }
        let uw = wrc.right - wrc.left;
        let uh = wrc.bottom - wrc.top;
        if uw <= 4 || uh <= 4 || uw > 7680 || uh > 4320 {
            return None;
        }

        // Exclude invisible Win11 DWM drop-shadow borders (typically 7-8px on left/right/bottom)
        // so PrintWindow never composites black shadow stripes into the pill's left/right edge.
        use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
        let mut vis_rc = wrc;
        let mut ext_rc = RECT::default();
        if DwmGetWindowAttribute(
            under_hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&mut ext_rc as *mut RECT).cast(),
            std::mem::size_of::<RECT>() as u32,
        )
        .is_ok()
            && ext_rc.right > ext_rc.left
            && ext_rc.bottom > ext_rc.top
        {
            vis_rc.left = ext_rc.left.max(wrc.left);
            vis_rc.top = ext_rc.top.max(wrc.top);
            vis_rc.right = ext_rc.right.min(wrc.right);
            vis_rc.bottom = ext_rc.bottom.min(wrc.bottom);
        }

        let ix0 = target_rc.0.max(vis_rc.left);
        let iy0 = target_rc.1.max(vis_rc.top);
        let ix1 = target_rc.2.min(vis_rc.right);
        let iy1 = target_rc.3.min(vis_rc.bottom);
        if ix1 <= ix0 || iy1 <= iy0 {
            return None;
        }

        let screen_dc = GetDC(None);
        if screen_dc.0.is_null() {
            return None;
        }
        let src_dc = CreateCompatibleDC(screen_dc);
        let dst_dc = CreateCompatibleDC(screen_dc);
        if src_dc.0.is_null() || dst_dc.0.is_null() {
            if !src_dc.0.is_null() {
                let _ = DeleteDC(src_dc);
            }
            if !dst_dc.0.is_null() {
                let _ = DeleteDC(dst_dc);
            }
            ReleaseDC(None, screen_dc);
            return None;
        }

        let src_bmp = CreateCompatibleBitmap(screen_dc, uw, uh);
        let crop_w = ix1 - ix0;
        let crop_h = iy1 - iy0;
        let dst_bmp = CreateCompatibleBitmap(screen_dc, crop_w, crop_h);
        if src_bmp.0.is_null() || dst_bmp.0.is_null() {
            if !src_bmp.0.is_null() {
                let _ = DeleteObject(src_bmp);
            }
            if !dst_bmp.0.is_null() {
                let _ = DeleteObject(dst_bmp);
            }
            let _ = DeleteDC(src_dc);
            let _ = DeleteDC(dst_dc);
            ReleaseDC(None, screen_dc);
            return None;
        }

        let old_src = SelectObject(src_dc, src_bmp);
        let old_dst = SelectObject(dst_dc, dst_bmp);

        // PW_RENDERFULLCONTENT = 2 captures GPU-accelerated Chrome/Brave/Edge/Discord content!
        let pw_ok = PrintWindow(under_hwnd, src_dc, PRINT_WINDOW_FLAGS(2)).as_bool();
        let mut crop_rgba = Vec::new();
        if pw_ok {
            let blt_ok = BitBlt(
                dst_dc,
                0,
                0,
                crop_w,
                crop_h,
                src_dc,
                ix0 - wrc.left,
                iy0 - wrc.top,
                SRCCOPY,
            )
            .is_ok();
            if blt_ok {
                let mut bmi = BITMAPINFO::default();
                bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
                bmi.bmiHeader.biWidth = crop_w;
                bmi.bmiHeader.biHeight = -crop_h;
                bmi.bmiHeader.biPlanes = 1;
                bmi.bmiHeader.biBitCount = 32;
                bmi.bmiHeader.biCompression = BI_RGB.0;

                let mut bgra = vec![0u8; (crop_w * crop_h * 4) as usize];
                let rows = GetDIBits(
                    dst_dc,
                    dst_bmp,
                    0,
                    crop_h as u32,
                    Some(bgra.as_mut_ptr().cast()),
                    &mut bmi,
                    DIB_RGB_COLORS,
                );
                if rows > 0 {
                    // Reject pure-black DRM / unsupported hardware-overlay frames
                    let mut sum_luma: u64 = 0;
                    let mut samples: u64 = 0;
                    let step = ((bgra.len() / 4) / 256).max(1) * 4;
                    let mut i = 0;
                    while i + 3 < bgra.len() {
                        sum_luma += bgra[i] as u64 + bgra[i + 1] as u64 + bgra[i + 2] as u64;
                        samples += 1;
                        i += step;
                    }
                    if samples > 0 && (sum_luma / samples) >= 4 {
                        for chunk in bgra.as_chunks_mut::<4>().0 {
                            chunk.swap(0, 2);
                            chunk[3] = 255;
                        }
                        crop_rgba = bgra;
                    }
                }
            }
        }

        SelectObject(dst_dc, old_dst);
        SelectObject(src_dc, old_src);
        let _ = DeleteObject(dst_bmp);
        let _ = DeleteObject(src_bmp);
        let _ = DeleteDC(dst_dc);
        let _ = DeleteDC(src_dc);
        ReleaseDC(None, screen_dc);

        if crop_rgba.is_empty() {
            return None;
        }

        // Composite onto base monitor pixels so areas outside `under_hwnd` keep exact desktop/taskbar!
        let mut out_rgba = vec![20u8; (out_w * out_h * 4) as usize];
        if let Some(base) = base_monitor {
            for dy in 0..out_h {
                let sy = target_rc.1 + dy - base.screen_y;
                if sy < 0 || sy >= base.screen_h {
                    continue;
                }
                for dx in 0..out_w {
                    let sx = target_rc.0 + dx - base.screen_x;
                    if sx < 0 || sx >= base.screen_w {
                        continue;
                    }
                    let bi = ((sy as usize) * (base.width as usize) + (sx as usize)) * 4;
                    let oi = ((dy as usize) * (out_w as usize) + (dx as usize)) * 4;
                    if bi + 4 <= base.rgba.len() && oi + 4 <= out_rgba.len() {
                        out_rgba[oi..oi + 4].copy_from_slice(&base.rgba[bi..bi + 4]);
                    }
                }
            }
        } else {
            for px in out_rgba.as_chunks_mut::<4>().0 {
                px[0] = 16;
                px[1] = 20;
                px[2] = 34;
                px[3] = 255;
            }
        }

        let ox = (ix0 - target_rc.0) as usize;
        let oy = (iy0 - target_rc.1) as usize;
        let cw = crop_w as usize;
        let ch = crop_h as usize;
        let ow = out_w as usize;
        for row in 0..ch {
            let src_off = row * cw * 4;
            let dst_off = ((oy + row) * ow + ox) * 4;
            if src_off + cw * 4 <= crop_rgba.len() && dst_off + cw * 4 <= out_rgba.len() {
                out_rgba[dst_off..dst_off + cw * 4].copy_from_slice(&crop_rgba[src_off..src_off + cw * 4]);
            }
        }

        let content_hash = fast_frame_hash(&out_rgba, out_w as u32, out_h as u32);
        Some(BackdropFrame {
            width: out_w as u32,
            height: out_h as u32,
            rgba: Arc::from(out_rgba),
            version,
            content_hash,
            screen_x: target_rc.0,
            screen_y: target_rc.1,
            screen_w: out_w,
            screen_h: out_h,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::fast_frame_hash;

    #[test]
    fn fast_frame_hash_detects_content_and_size_changes() {
        let a = vec![42u8; 64 * 16 * 4];
        let mut b = a.clone();
        b[128] = 43;
        let h_a1 = fast_frame_hash(&a, 64, 16);
        let h_a2 = fast_frame_hash(&a, 64, 16);
        let h_b = fast_frame_hash(&b, 64, 16);
        let h_sz = fast_frame_hash(&a, 32, 32);
        assert_eq!(h_a1, h_a2);
        assert_ne!(h_a1, h_b);
        assert_ne!(h_a1, h_sz);
    }
}
