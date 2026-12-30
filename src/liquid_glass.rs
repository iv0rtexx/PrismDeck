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
    /// Physical screen coordinates covered by this backdrop image.
    /// Allows the shader to sample exact live desktop pixels during dragging
    /// and edge morphing with zero stretching or self-mirroring!
    pub screen_x: i32,
    pub screen_y: i32,
    pub screen_w: i32,
    pub screen_h: i32,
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

const FRAG_SRC: &str = r#"#version 330 core
in vec2 v_ndc;
out vec4 fragColor;

uniform sampler2D u_backdrop;
uniform float u_has_backdrop;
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
uniform float u_eco_mode;      // 1.0 for Game Mode lightweight Eco Glass (skips 13-tap blur)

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

vec3 sampleBackdrop(vec2 uv) {
    vec3 fallbackObsidian = mix(vec3(0.06, 0.08, 0.14), vec3(0.11, 0.14, 0.22), 1.0 - uv.y);
    if (u_has_backdrop <= 0.5 || u_backdrop_sub.z <= 0.0001 || u_backdrop_sub.w <= 0.0001) {
        return fallbackObsidian;
    }
    // `dock.rs` already zeroes `u_backdrop_sub.zw` whenever the backdrop doesn't cover the panel.
    // Clamping smoothly inside `[0.002, 0.998]` prevents blur/refraction kernel taps near the
    // pill's left/right/top/bottom edges from snapping to dark fallback and causing edge streaks.
    vec2 mapped = clamp(u_backdrop_sub.xy + uv * u_backdrop_sub.zw, vec2(0.002), vec2(0.998));
    return texture(u_backdrop, mapped).rgb;
}

// 13-tap Gaussian-weighted dual-ring Vogel disc frosted blur (smooth & creamy,
// ~2x fewer GPU texture fetches than 25 taps, strictly scissor-clipped to the pill!).
vec3 sampleBlur(vec2 uv, float blurPx) {
    vec2 texel = blurPx / max(u_resolution, vec2(1.0));
    const float GOLDEN = 2.39996323;
    vec3 acc = sampleBackdrop(uv) * 1.6;
    float wSum = 1.6;

    // Inner ring (4 cardinal-rotated taps)
    for (int i = 0; i < 4; i++) {
        float a = float(i) * 1.5707963 + 0.42;
        vec2 off = vec2(cos(a), sin(a)) * 0.42 * texel;
        float w = 1.1;
        acc += sampleBackdrop(uv + off) * w;
        wSum += w;
    }

    // Outer silky ring (8 golden-angle taps)
    for (int i = 0; i < 8; i++) {
        float fi = float(i) + 0.5;
        float r = sqrt(fi / 8.0);
        float a = fi * GOLDEN;
        vec2 off = vec2(cos(a), sin(a)) * r * texel;
        float w = exp(-r * r * 1.5);
        acc += sampleBackdrop(uv + off) * w;
        wSum += w;
    }
    return acc / wSum;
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
    float fillMask = 1.0 - smoothstep(-1.0, 1.0, d);

    // Grounded ambient drop shadow
    float dShadow = sdRoundRect(p - vec2(0.0, 5.0), u_pill_half + vec2(1.5), u_radius + 1.5);
    float shadow = (1.0 - smoothstep(-2.0, 24.0, dShadow)) * 0.46 * (1.0 - fillMask);
    vec3 shadowCol = vec3(0.01, 0.02, 0.06);

    // Subtle colored ambient glow outside the pill for active tint / launch halo
    float themeGlowStr = max(u_accent_str, u_tint_amount * (0.28 + 0.24 * u_aurora));
    vec3 themeGlowCol = (u_accent_str > 0.05) ? u_accent : u_tint_color;
    float coordNorm = clamp(
        (u_pill_half.x >= u_pill_half.y)
            ? ((p.x / max(u_pill_half.x, 1.0)) * 0.5 + 0.5)
            : ((p.y / max(u_pill_half.y, 1.0)) * 0.5 + 0.5),
        0.0,
        1.0
    );
    if (u_aurora > 0.5 && u_accent_str <= 0.05) {
        themeGlowCol = auroraPalette(u_time * 0.08 + coordNorm * 0.55);
    }

    float halo = 0.0;
    if (themeGlowStr > 0.005) {
        float dHalo = max(d, 0.0);
        halo = exp(-dHalo * 0.13) * themeGlowStr * 0.48 * (1.0 - fillMask);
    }

    vec3 outRgb = shadowCol * shadow + themeGlowCol * halo;
    float outA = clamp(shadow + halo * 0.72, 0.0, 1.0);

    if (fillMask > 0.001) {
        vec2 n = sdGrad(p, u_pill_half, u_radius);

        // Convex liquid bezel curve
        float bevelW = clamp(min(u_pill_half.x, u_pill_half.y) * 0.64, 16.0, 30.0);
        float depth = clamp(-d / bevelW, 0.0, 1.0);
        float rimCurve = pow(1.0 - depth, 2.25);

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
            float wave = exp(-pow((rDist - rRadius) / 22.0, 2.0)) * (1.0 - u_ripple_prog);
            vec2 rDir = (rDist > 0.5) ? (rVec / rDist) : vec2(0.0, 1.0);
            rippleUv = rDir * wave * 15.0 / max(u_resolution, vec2(1.0));
            rippleGlow = wave * 0.42;
        }

        // Chromatic dispersion (prism split) along the curved bezel (disabled in Acrylic mode for crisp text/icons)
        float dispPx = (u_acrylic > 0.5) ? 0.0 : (rimCurve * 3.6 + rippleGlow * 6.0);
        vec2 dispUv = (n * -dispPx) / max(u_resolution, vec2(1.0));

        vec3 refracted;
        if (u_eco_mode > 0.5) {
            // Game Mode (Eco Glass): skip all 13 blur texture fetches & chromatic dispersion
            // for ultra-low open-dock GPU usage while preserving the rounded SDF silhouette.
            refracted = (u_is_light > 0.5)
                ? vec3(0.84, 0.88, 0.94)
                : mix(vec3(0.06, 0.08, 0.14), vec3(0.11, 0.14, 0.21), 1.0 - uvTop.y);
        } else {
            // Strong creamy frosted blur inside; Acrylic uses uniform deep Fluent Gaussian blur across the whole pill
            float maxBlur = (u_acrylic > 0.5)
                ? mix(16.0, 34.0, clamp(u_frost, 0.0, 1.0))
                : mix(8.0, 28.0, clamp(u_frost, 0.0, 1.0));
            float minBlur = (u_acrylic > 0.5) ? maxBlur : (maxBlur * 0.42);
            float blurPx = mix(minBlur, maxBlur, smoothstep(0.0, 0.72, depth));

            vec2 sampleUv = uvTop + lensUv + rippleUv;
            vec3 baseBlur = sampleBlur(sampleUv, blurPx);
            float dispBlend = (u_acrylic > 0.5) ? 0.0 : clamp(rimCurve * 0.95 + rippleGlow * 1.4, 0.0, 1.0);
            float rCh = mix(baseBlur.r, sampleBackdrop(sampleUv + dispUv).r, dispBlend * 0.72);
            float bCh = mix(baseBlur.b, sampleBackdrop(sampleUv - dispUv).b, dispBlend * 0.72);
            refracted = boostSaturation(vec3(rCh, baseBlur.g, bCh), (u_acrylic > 0.5) ? 1.18 : 1.44);
        }

        // Adaptive liquid tint + user color theme (or live Aurora shift!)
        float bgLuma = dot(refracted, vec3(0.2126, 0.7152, 0.0722));
        vec3 baseGlass = (u_acrylic > 0.5)
            ? mix(vec3(0.08, 0.10, 0.15), vec3(0.18, 0.21, 0.28), smoothstep(0.12, 0.85, bgLuma))
            : mix(vec3(0.06, 0.08, 0.14), vec3(0.16, 0.19, 0.28), smoothstep(0.15, 0.85, bgLuma));
        vec3 activeTint = u_tint_color;
        if (u_aurora > 0.5 && u_eco_mode <= 0.5) {
            float flow = u_time * 0.085 + coordNorm * 0.62 + (p.y / max(u_pill_half.y, 1.0)) * 0.08;
            activeTint = auroraPalette(flow);
        }
        vec3 targetTint = mix(baseGlass, activeTint, clamp(u_tint_amount * (0.95 + 0.15 * u_aurora), 0.0, 1.0));
        float baseMix = (u_acrylic > 0.5)
            ? mix(0.46, 0.62, smoothstep(0.10, 0.85, bgLuma))
            : mix(0.28, 0.44, smoothstep(0.10, 0.85, bgLuma));
        if (u_is_light > 0.5) {
            // Refined translucent frosted daylight glass (high legibility with dark ink, zero whitewash)
            targetTint = mix(vec3(0.86, 0.90, 0.95), activeTint, 0.46);
            baseMix = mix(0.42, 0.58, clamp(u_tint_amount, 0.0, 1.0));
        } else {
            // Adaptive contrast protection: deepen dark glass tint slightly over pure-white pages
            // so dark themes (Obsidian, Cyber Dusk, Nordic Slate) stay vivid and legible everywhere.
            float brightBgBoost = smoothstep(0.55, 0.95, bgLuma) * 0.24;
            baseMix = mix(baseMix, 0.72, u_tint_amount * 0.50) + brightBgBoost;
        }
        if (u_eco_mode > 0.5) {
            baseMix = max(baseMix, 0.74);
        }
        vec3 glass = mix(refracted, targetTint, clamp(baseMix, 0.18, 0.84));

        // Top curved dome sheen (softer satin finish in Acrylic/Light/Eco modes)
        float normY = clamp((p.y / max(u_pill_half.y, 1.0)) * 0.5 + 0.5, 0.0, 1.0);
        float sheenScale = (u_acrylic > 0.5 || u_eco_mode > 0.5) ? 0.50 : 1.0;
        float topSheen = pow(max(1.0 - normY, 0.0), 2.6) * 0.15 * sheenScale;
        glass += mix(vec3(0.90, 0.95, 1.0), activeTint, 0.28 * u_tint_amount) * topSheen;

        // Subtle etched-glass / Acrylic satin micro-grain
        float micro = (microHash(gl_FragCoord.xy) - 0.5) * ((u_acrylic > 0.5) ? 0.012 : 0.016);
        glass += vec3(micro);

        // Cursor-tilted Fresnel specular rim + cool bounce
        float fresnel = pow(1.0 - depth, 3.2);
        vec2 cursorTilt = (u_cursor_active > 0.05)
            ? normalize((u_cursor - u_pill_center) / max(u_pill_half, vec2(1.0)) + vec2(-0.35, -0.94))
            : normalize(vec2(-0.35, -0.94));
        vec2 lightDir = normalize(mix(vec2(-0.35, -0.94), cursorTilt, 0.55));
        float keyLight = pow(clamp(dot(n, lightDir) * 0.5 + 0.5, 0.0, 1.0), 1.55);
        float bounceLight = clamp(dot(n, -lightDir), 0.0, 1.0);

        // Inner optical caustic lip
        float caustic = exp(-pow((d + 3.4) / 2.4, 2.0)) * fillMask;
        vec3 causticCol = (u_accent_str > 0.05)
            ? mix(vec3(0.86, 0.94, 1.0), u_accent, u_accent_str * 0.7)
            : mix(vec3(0.88, 0.95, 1.0), activeTint, clamp(u_tint_amount * 1.15, 0.0, 0.9));
        glass += causticCol * caustic * 0.20;

        // Slow drifting specular prism glint
        float sweepPos = fract(u_time * 0.085);
        float sweep = exp(-pow((coordNorm - sweepPos) * 5.0, 2.0)) * fresnel * 0.38;
        vec3 prismGlint = (u_aurora > 0.5)
            ? activeTint
            : mix(vec3(0.68, 0.90, 1.0), vec3(0.96, 0.72, 1.0), coordNorm);

        // Cursor-following glare pool
        float cDist = length(px - u_cursor);
        float cGlare = exp(-pow(cDist / 96.0, 2.0)) * u_cursor_active;
        glass += mix(vec3(0.84, 0.92, 1.0), activeTint, 0.3 * u_tint_amount) * cGlare * 0.16;
        float cRim = exp(-pow(cDist / 116.0, 2.0)) * u_cursor_active * fresnel * 0.52;

        float outerEdge = smoothstep(-2.0, -0.25, d) * fillMask;
        vec3 rimCol = vec3(1.0) * (fresnel * (0.24 + 0.42 * keyLight) + cRim)
                    + mix(vec3(0.55, 0.78, 1.0), activeTint, 0.55 * u_tint_amount) * (fresnel * bounceLight * 0.28)
                    + prismGlint * sweep;

        vec3 edgeTint = mix(vec3(0.92, 0.96, 1.0), activeTint, clamp(u_tint_amount * 0.85 + u_aurora * 0.35, 0.0, 0.85));
        if (u_accent_str > 0.02) {
            edgeTint = mix(edgeTint, u_accent, u_accent_str * 0.88);
        } else if (u_snapped > 0.5) {
            edgeTint = mix(edgeTint, vec3(0.22, 0.74, 0.98), 0.85);
        }

        glass += rimCol * 0.78;
        glass = mix(glass, edgeTint, outerEdge * mix(0.50, 0.84, max(u_accent_str, u_snapped)));
        glass += u_accent * (rippleGlow + u_accent_str * 0.16 * fresnel);

        vec3 premulGlass = clamp(glass, 0.0, 1.0);
        outRgb = mix(outRgb, premulGlass, fillMask);
        outA = mix(outA, 1.0, fillMask);
    }

    float finalA = clamp(outA * u_opacity, 0.0, 1.0);
    fragColor = vec4(outRgb * u_opacity, finalA);
}
"#;

pub struct LiquidGlassRenderer {
    program: glow::Program,
    vao: glow::VertexArray,
    backdrop_tex: glow::Texture,
    uploaded_version: u64,
    uploaded_size: (u32, u32),
    has_backdrop: bool,
    u_backdrop: Option<glow::UniformLocation>,
    u_has_backdrop: Option<glow::UniformLocation>,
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

            let vao = gl.create_vertex_array().ok()?;
            let backdrop_tex = gl.create_texture().ok()?;
            gl.bind_texture(glow::TEXTURE_2D, Some(backdrop_tex));
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
            gl.bind_texture(glow::TEXTURE_2D, None);

            Some(Self {
                u_backdrop: gl.get_uniform_location(program, "u_backdrop"),
                u_has_backdrop: gl.get_uniform_location(program, "u_has_backdrop"),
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
                program,
                vao,
                backdrop_tex,
                uploaded_version: 0,
                uploaded_size: (0, 0),
                has_backdrop: false,
            })
        }
    }

    pub fn paint(
        &mut self,
        gl: &glow::Context,
        info: &PaintCallbackInfo,
        uniforms: &GlassUniforms,
        backdrop_slot: &Arc<Mutex<Option<BackdropFrame>>>,
    ) {
        if let Ok(guard) = backdrop_slot.lock() {
            if let Some(ref frame) = *guard {
                if frame.version != self.uploaded_version && frame.width > 0 && frame.height > 0 {
                    unsafe {
                        gl.bind_texture(glow::TEXTURE_2D, Some(self.backdrop_tex));
                        gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
                        let new_size = (frame.width, frame.height);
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
                    self.uploaded_version = frame.version;
                    self.has_backdrop = true;
                }
            }
        }

        let res_w = info.viewport.width();
        let res_h = info.viewport.height();
        let vp = info.viewport_in_pixels();
        let ppp = info.pixels_per_point;
        let pad = 32.0;
        let clip_x = vp.left_px + ((uniforms.rect.min.x - pad) * ppp).floor().max(0.0) as i32;
        let clip_w = ((uniforms.rect.width() + pad * 2.0) * ppp).ceil().max(1.0) as i32;
        let clip_top_px = ((uniforms.rect.min.y - pad) * ppp).floor().max(0.0);
        let clip_h = ((uniforms.rect.height() + pad * 2.0) * ppp).ceil().max(1.0);
        let clip_y = vp.from_bottom_px + (vp.height_px as f32 - clip_top_px - clip_h).floor().max(0.0) as i32;

        unsafe {
            gl.enable(glow::SCISSOR_TEST);
            gl.scissor(clip_x, clip_y, clip_w, clip_h as i32);
            gl.use_program(Some(self.program));
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.backdrop_tex));
            gl.uniform_1_i32(self.u_backdrop.as_ref(), 0);
            gl.uniform_1_f32(
                self.u_has_backdrop.as_ref(),
                if self.has_backdrop { 1.0 } else { 0.0 },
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

            gl.bind_vertex_array(Some(self.vao));
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            gl.bind_vertex_array(None);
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
        Some(BackdropFrame {
            width: width as u32,
            height: height as u32,
            rgba: Arc::from(rgba),
            version,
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

        Some(BackdropFrame {
            width: out_w as u32,
            height: out_h as u32,
            rgba: Arc::from(out_rgba),
            version,
            screen_x: target_rc.0,
            screen_y: target_rc.1,
            screen_w: out_w,
            screen_h: out_h,
        })
    }
}
