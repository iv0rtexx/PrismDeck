use eframe::glow::{self, HasContext};
use egui::{PaintCallbackInfo, Rect};
use std::sync::{Arc, Mutex};
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits,
    ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, SRCCOPY,
};

#[derive(Clone)]
pub struct BackdropFrame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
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
    vec2 mapped = u_backdrop_sub.xy + uv * u_backdrop_sub.zw;
    mapped = clamp(mapped, vec2(0.001), vec2(0.999));
    if (u_has_backdrop > 0.5) {
        return texture(u_backdrop, mapped).rgb;
    }
    // Clean fallback gradient when backdrop capture isn't ready yet
    return mix(vec3(0.07, 0.09, 0.16), vec3(0.14, 0.17, 0.28), 1.0 - uv.y);
}

// 11-tap fast golden-angle Vogel disc frosted blur (4.5x faster than 3x17 taps!)
vec3 sampleBlur(vec2 uv, float blurPx) {
    vec2 texel = blurPx / max(u_resolution, vec2(1.0));
    const float GOLDEN = 2.39996323;
    vec3 acc = sampleBackdrop(uv) * 1.5;
    float wSum = 1.5;
    for (int i = 0; i < 10; i++) {
        float fi = float(i) + 0.5;
        float r = sqrt(fi / 10.0);
        float a = fi * GOLDEN;
        vec2 off = vec2(cos(a), sin(a)) * r * texel;
        float w = mix(1.15, 0.55, r);
        acc += sampleBackdrop(uv + off) * w;
        wSum += w;
    }
    return acc / wSum;
}

vec3 boostSaturation(vec3 col, float sat) {
    float luma = dot(col, vec3(0.2126, 0.7152, 0.0722));
    return clamp(mix(vec3(luma), col, sat), 0.0, 1.0);
}

// Fine optical micro-roughness hash for tactile etched-glass sheen (Tahoe / iOS 26 style)
float microHash(vec2 p) {
    vec3 p3 = fract(vec3(p.xyx) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}

void main() {
    // Convert NDC to top-left logical coordinates
    vec2 uvTop = vec2(v_ndc.x * 0.5 + 0.5, 0.5 - v_ndc.y * 0.5);
    vec2 px = uvTop * u_resolution;
    vec2 p = px - u_pill_center;

    float d = sdRoundRect(p, u_pill_half, u_radius);

    // Smooth anti-aliased pill mask
    float fillMask = 1.0 - smoothstep(-1.0, 1.0, d);

    // Soft grounded multi-stop ambient drop shadow outside pill
    float dShadow = sdRoundRect(p - vec2(0.0, 4.5), u_pill_half + vec2(1.0), u_radius + 1.0);
    float shadow = (1.0 - smoothstep(-2.0, 22.0, dShadow)) * 0.44 * (1.0 - fillMask);
    vec3 shadowCol = vec3(0.01, 0.02, 0.06);

    // Optional outer neon launch halo
    float halo = 0.0;
    if (u_accent_str > 0.005) {
        float dHalo = max(d, 0.0);
        halo = exp(-dHalo * 0.14) * u_accent_str * 0.55 * (1.0 - fillMask);
    }

    vec3 outRgb = shadowCol * shadow + u_accent * halo;
    float outA = clamp(shadow + halo * 0.75, 0.0, 1.0);

    if (fillMask > 0.001) {
        vec2 n = sdGrad(p, u_pill_half, u_radius);

        // Optical glass thickness / convex bezel curve (Apple Liquid Glass / rf-glass style)
        float bevelW = clamp(min(u_pill_half.x, u_pill_half.y) * 0.62, 16.0, 28.0);
        float depth = clamp(-d / bevelW, 0.0, 1.0);
        float rimCurve = pow(1.0 - depth, 2.35);

        // Snell-inspired lens displacement along outward SDF normal
        float lensStrength = rimCurve * 20.0;
        vec2 lensUv = (n * -lensStrength) / max(u_resolution, vec2(1.0));

        // Refractive launch shockwave ripple traveling outward through the liquid glass
        vec2 rippleUv = vec2(0.0);
        float rippleGlow = 0.0;
        if (u_ripple_prog > 0.001 && u_ripple_prog < 1.0) {
            vec2 rVec = px - u_ripple_origin;
            float rDist = length(rVec);
            float rRadius = u_ripple_prog * (u_pill_half.x * 2.25);
            float wave = exp(-pow((rDist - rRadius) / 20.0, 2.0)) * (1.0 - u_ripple_prog);
            vec2 rDir = (rDist > 0.5) ? (rVec / rDist) : vec2(0.0, 1.0);
            rippleUv = rDir * wave * 14.0 / max(u_resolution, vec2(1.0));
            rippleGlow = wave * 0.38;
        }

        // Subtle chromatic dispersion (prism fringe!) along the curved bezel rim
        float dispPx = (rimCurve * 2.8 + rippleGlow * 5.0);
        vec2 dispUv = (n * -dispPx) / max(u_resolution, vec2(1.0));

        // Frosted blur: tighter & sharper at the curved refracting rim, silky frosted inside
        float blurPx = mix(5.5, 13.5, smoothstep(0.0, 0.85, depth));

        vec2 sampleUv = uvTop + lensUv + rippleUv;
        // Single frosted blur pass + 2 crisp edge-only chromatic dispersion taps (13 taps total vs 51!)
        vec3 baseBlur = sampleBlur(sampleUv, blurPx);
        float dispBlend = clamp(rimCurve * 0.9 + rippleGlow * 1.4, 0.0, 1.0);
        float rCh = mix(baseBlur.r, sampleBackdrop(sampleUv + dispUv).r, dispBlend * 0.65);
        float bCh = mix(baseBlur.b, sampleBackdrop(sampleUv - dispUv).b, dispBlend * 0.65);
        vec3 refracted = boostSaturation(vec3(rCh, baseBlur.g, bCh), 1.32);

        // Adaptive liquid tint based on live backdrop luminance
        float bgLuma = dot(refracted, vec3(0.2126, 0.7152, 0.0722));
        vec3 darkGlass = vec3(0.06, 0.08, 0.14);
        vec3 frostyTint = mix(darkGlass, vec3(0.14, 0.17, 0.25), smoothstep(0.15, 0.85, bgLuma));
        float tintMix = mix(0.38, 0.52, smoothstep(0.1, 0.85, bgLuma));
        vec3 glass = mix(refracted, frostyTint, tintMix);

        // Top-half curved dome caustic / vertical liquid gradient
        float normY = clamp((p.y / max(u_pill_half.y, 1.0)) * 0.5 + 0.5, 0.0, 1.0);
        float topSheen = pow(max(1.0 - normY, 0.0), 2.8) * 0.16;
        glass += vec3(0.86, 0.92, 1.0) * topSheen;

        // Subtle etched-glass micro-grain (breaks plastic smoothness, never noisy)
        float micro = (microHash(gl_FragCoord.xy) - 0.5) * 0.018;
        glass += vec3(micro);

        // Fresnel inner specular rim with cursor-tilted key light + cool bottom bounce
        float fresnel = pow(1.0 - depth, 3.4);
        vec2 cursorTilt = (u_cursor_active > 0.05)
            ? normalize((u_cursor - u_pill_center) / max(u_pill_half, vec2(1.0)) + vec2(-0.35, -0.94))
            : normalize(vec2(-0.35, -0.94));
        vec2 lightDir = normalize(mix(vec2(-0.35, -0.94), cursorTilt, 0.55));
        float keyLight = pow(clamp(dot(n, lightDir) * 0.5 + 0.5, 0.0, 1.0), 1.6);
        float bounceLight = clamp(dot(n, -lightDir), 0.0, 1.0);

        // Crisp inner optical caustic band right inside the curved glass lip
        float caustic = exp(-pow((d + 3.2) / 2.2, 2.0)) * fillMask;
        glass += mix(vec3(0.85, 0.94, 1.0), u_accent, u_accent_str * 0.65) * caustic * 0.14;

        // Slow animated specular prism glint drifting across the glass edge
        float sweepCoord = (p.x / max(u_pill_half.x, 1.0)) * 0.5 + 0.5;
        float sweepPos = fract(u_time * 0.09);
        float sweep = exp(-pow((sweepCoord - sweepPos) * 5.2, 2.0)) * fresnel * 0.36;
        vec3 prismGlint = mix(vec3(0.62, 0.88, 1.0), vec3(0.95, 0.72, 1.0), sweepCoord);

        // Dynamic cursor-following liquid glare spot
        float cDist = length(px - u_cursor);
        float cGlare = exp(-pow(cDist / 92.0, 2.0)) * u_cursor_active;
        glass += vec3(0.80, 0.90, 1.0) * cGlare * 0.15;
        float cRim = exp(-pow(cDist / 112.0, 2.0)) * u_cursor_active * fresnel * 0.48;

        // Combine specular highlights + thin crisp refractive bevel edge
        float outerEdge = smoothstep(-2.0, -0.3, d) * fillMask;
        vec3 rimCol = vec3(1.0) * (fresnel * (0.22 + 0.38 * keyLight) + cRim)
                    + vec3(0.55, 0.78, 1.0) * (fresnel * bounceLight * 0.24)
                    + prismGlint * sweep;

        // Crisp subtle 1px glass edge highlight (or accent/snap tint)
        vec3 edgeTint = vec3(0.92, 0.96, 1.0);
        if (u_accent_str > 0.02) {
            edgeTint = mix(edgeTint, u_accent, u_accent_str * 0.88);
        } else if (u_snapped > 0.5) {
            edgeTint = mix(edgeTint, vec3(0.22, 0.74, 0.98), 0.85);
        }

        glass += rimCol * 0.72;
        glass = mix(glass, edgeTint, outerEdge * mix(0.46, 0.82, max(u_accent_str, u_snapped)));
        glass += u_accent * (rippleGlow + u_accent_str * 0.16 * fresnel);

        // Composite glass over shadow/halo using premultiplied alpha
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
    has_backdrop: bool,
    // Cached uniform locations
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
                program,
                vao,
                backdrop_tex,
                uploaded_version: 0,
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
        // Upload fresh backdrop texture only when a new capture version arrives
        if let Ok(guard) = backdrop_slot.lock() {
            if let Some(ref frame) = *guard {
                if frame.version != self.uploaded_version && frame.width > 0 && frame.height > 0 {
                    unsafe {
                        gl.bind_texture(glow::TEXTURE_2D, Some(self.backdrop_tex));
                        gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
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
        let pad = 28.0;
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

/// Captures the exact physical screen rectangle behind our window via GDI BitBlt.
/// Works seamlessly when WDA_EXCLUDEFROMCAPTURE is set on our HWND so our own pill
/// never appears inside the captured backdrop.
pub fn capture_screen_rect_rgba(x: i32, y: i32, width: i32, height: i32, version: u64) -> Option<BackdropFrame> {
    if width <= 0 || height <= 0 || width > 4096 || height > 2048 {
        return None;
    }
    // Downscale by 2x logically? Keep crisp 1:1 up to 1600px wide for true lens detail!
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
            bmi.bmiHeader.biHeight = -height; // top-down rows matching UV top-left origin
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
                // Convert BGRA -> RGBA in place (opaque backdrop)
                for chunk in bgra.chunks_exact_mut(4) {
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
            rgba,
            version,
            screen_x: x,
            screen_y: y,
            screen_w: width,
            screen_h: height,
        })
    }
}
