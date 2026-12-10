//! GLES 3.0 renderer: consumes the shared `Instance` array. One instanced draw call (one program, no blending):
//! the fragment shader composes background, glyph (texelFetch from the R8 atlas) and decorations/cursor per cell.
//! Three VBO/VAO pairs rotate per frame so we never rewrite a buffer the GPU may still be reading.
use crate::egl::*;
use glow::HasContext;
use std::ffi::CString;
use termux_render::images::{has_below_text, ImageQuad};
use termux_render::{Atlas, FontSet, Instance, InstanceBuffer, Palette};

const VS: &str = r#"#version 300 es
precision highp float;
precision highp int;
layout(location=0) in uvec2 a_cell;
layout(location=1) in uvec4 a_glyph;
layout(location=2) in ivec2 a_off;
layout(location=3) in uint a_fg;
layout(location=4) in uint a_bg;
layout(location=5) in uint a_flags;
uniform vec2 u_cell;
uniform vec2 u_view;
uniform float u_oy;
uniform float u_flip;
vec4 unpack(uint c){ return vec4(float(c & 255u), float((c >> 8) & 255u), float((c >> 16) & 255u), float(c >> 24)) / 255.0; }
out vec2 v_local;
flat out vec4 v_fg;
flat out vec4 v_bg;
flat out uvec4 v_glyph;
flat out ivec2 v_off;
flat out uint v_flags;
void main(){
  if ((a_flags & 256u) != 0u) { gl_Position = vec4(2.0, 2.0, 0.0, 1.0); v_local = vec2(0.0); v_fg = vec4(0.0); v_bg = vec4(0.0); v_glyph = uvec4(0u); v_off = ivec2(0); v_flags = 0u; return; }
  vec2 corner = vec2(float(gl_VertexID & 1), float((gl_VertexID >> 1) & 1));
  float span = ((a_flags & 4u) != 0u) ? 2.0 : 1.0;
  vec2 size = vec2(u_cell.x * span, u_cell.y);
  vec2 pos = vec2(a_cell) * u_cell + corner * size + vec2(0.0, u_oy);
  gl_Position = vec4(pos.x / u_view.x * 2.0 - 1.0, (1.0 - pos.y / u_view.y * 2.0) * u_flip, 0.0, 1.0);
  v_local = corner * size;
  v_fg = unpack(a_fg); v_bg = unpack(a_bg);
  v_glyph = a_glyph; v_off = a_off; v_flags = a_flags;
}"#;

const FS: &str = r#"#version 300 es
precision highp float;
precision highp int;
in vec2 v_local;
flat in vec4 v_fg;
flat in vec4 v_bg;
flat in uvec4 v_glyph;
flat in ivec2 v_off;
flat in uint v_flags;
uniform sampler2D u_tex;
uniform sampler2D u_ctex; // colour glyphs (premultiplied RGBA)
uniform vec2 u_cell;
uniform vec4 u_cursor;
uniform vec4 u_trans; // rgb = default background, a = 1 when default-background cells must be transparent
out vec4 o;
void main(){
  bool clear = u_trans.a > 0.5 && v_bg.rgb == u_trans.rgb;
  vec3 c = v_bg.rgb;
  float cover = clear ? 0.0 : 1.0;
  ivec2 g = ivec2(floor(v_local)) - v_off;
  if ((v_flags & 512u) == 0u && v_glyph.z != 0u && g.x >= 0 && g.y >= 0 && g.x < int(v_glyph.z) && g.y < int(v_glyph.w)) {
    float a = texelFetch(u_tex, ivec2(v_glyph.xy) + g, 0).r;
    if (clear) { c = v_fg.rgb; cover = max(cover, a); } else { c = mix(c, v_fg.rgb, a); }
  }
  if ((v_flags & 512u) != 0u && v_glyph.z != 0u && g.x >= 0 && g.y >= 0 && g.x < int(v_glyph.z) && g.y < int(v_glyph.w)) {
    vec4 t = texelFetch(u_ctex, ivec2(v_glyph.xy) + g, 0);
    if (clear) { c = t.a > 0.0 ? t.rgb / t.a : c; cover = max(cover, t.a); } else { c = t.rgb + c * (1.0 - t.a); }
  }
  float y = v_local.y;
  if ((v_flags & 1u) != 0u && y >= u_cell.y - 2.0 && y < u_cell.y - 1.0) { c = v_fg.rgb; cover = 1.0; }
  if ((v_flags & 8u) != 0u && ((y >= u_cell.y - 2.0 && y < u_cell.y - 1.0) || (y >= u_cell.y - 4.0 && y < u_cell.y - 3.0))) { c = v_fg.rgb; cover = 1.0; }
  if ((v_flags & 2u) != 0u && y >= floor(u_cell.y * 0.5) && y < floor(u_cell.y * 0.5) + 1.0) { c = v_fg.rgb; cover = 1.0; }
  if ((v_flags & 64u) != 0u && y >= u_cell.y - floor(u_cell.y * 0.25)) { c = u_cursor.rgb; cover = 1.0; }
  if ((v_flags & 128u) != 0u && v_local.x < floor(u_cell.x * 0.25)) { c = u_cursor.rgb; cover = 1.0; }
  o = vec4(c, cover);
}"#;

const RING: usize = 3;

struct Uniforms {
    cell: Option<glow::UniformLocation>,
    view: Option<glow::UniformLocation>,
    oy: Option<glow::UniformLocation>,
    flip: Option<glow::UniformLocation>,
    cursor: Option<glow::UniformLocation>,
    tex: Option<glow::UniformLocation>,
    trans: Option<glow::UniformLocation>,
    ctex: Option<glow::UniformLocation>,
}

pub struct GlRenderer {
    dpy: EGLDisplay,
    surf: EGLSurface,
    ctx: EGLContext,
    gl: glow::Context,
    prog: glow::Program,
    vaos: [glow::VertexArray; RING],
    vbos: [glow::Buffer; RING],
    ring: usize,
    tex: glow::Texture,
    ctex: glow::Texture,
    uni: Uniforms,
    atlas_gen: u32,
    atlas_len: usize,
    color_gen: u32,
    color_len: usize,
    window: usize,
    /// CLOCK_MONOTONIC ns just before eglSwapBuffers in the last draw (latency probe)
    pub swap_start_ns: u64,
    /// per-stage ns of the last draw: upload, atlas, uniforms+viewport+clear, draw call, (unused)
    pub stage_ns: [u64; 5],
    direct: Option<crate::direct::Direct>,
    direct_fbos: Vec<glow::Framebuffer>,
    images: Option<crate::gimg::ImageGl>,
}

fn mono_ns() -> u64 {
    let mut ts = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut ts) };
    ts.tv_sec as u64 * 1_000_000_000 + ts.tv_nsec as u64
}

fn compile(gl: &glow::Context, vs: &str, fs: &str) -> Result<glow::Program, String> {
    unsafe {
        let p = gl.create_program()?;
        let mut shaders = Vec::new();
        for (ty, src) in [(glow::VERTEX_SHADER, vs), (glow::FRAGMENT_SHADER, fs)] {
            let s = gl.create_shader(ty)?;
            gl.shader_source(s, src);
            gl.compile_shader(s);
            if !gl.get_shader_compile_status(s) {
                return Err(format!("shader: {}", gl.get_shader_info_log(s)));
            }
            gl.attach_shader(p, s);
            shaders.push(s);
        }
        gl.link_program(p);
        if !gl.get_program_link_status(p) {
            return Err(format!("link: {}", gl.get_program_info_log(p)));
        }
        for s in shaders {
            gl.detach_shader(p, s);
            gl.delete_shader(s);
        }
        Ok(p)
    }
}

unsafe fn setup_vao(gl: &glow::Context, vao: glow::VertexArray, vbo: glow::Buffer) {
    gl.bind_vertex_array(Some(vao));
    gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
    let stride = std::mem::size_of::<Instance>() as i32;
    gl.enable_vertex_attrib_array(0);
    gl.vertex_attrib_pointer_i32(0, 2, glow::UNSIGNED_SHORT, stride, 0);
    gl.enable_vertex_attrib_array(1);
    gl.vertex_attrib_pointer_i32(1, 4, glow::UNSIGNED_SHORT, stride, 4);
    gl.enable_vertex_attrib_array(2);
    gl.vertex_attrib_pointer_i32(2, 2, glow::SHORT, stride, 12);
    gl.enable_vertex_attrib_array(3);
    gl.vertex_attrib_pointer_i32(3, 1, glow::UNSIGNED_INT, stride, 16);
    gl.enable_vertex_attrib_array(4);
    gl.vertex_attrib_pointer_i32(4, 1, glow::UNSIGNED_INT, stride, 20);
    gl.enable_vertex_attrib_array(5);
    gl.vertex_attrib_pointer_i32(5, 1, glow::UNSIGNED_INT, stride, 24);
    for i in 0..6 {
        gl.vertex_attrib_divisor(i, 1);
    }
}

impl GlRenderer {
    pub fn new(window: usize, fonts: &FontSet) -> Result<GlRenderer, String> {
        Self::new_with(window, fonts, None)
    }

    /// Present through our own AHardwareBuffer swapchain + ASurfaceTransaction (size = surface size in px).
    pub fn new_direct(window: usize, fonts: &FontSet, w: i32, h: i32) -> Result<GlRenderer, String> {
        Self::new_with(window, fonts, Some((w, h)))
    }

    fn new_with(window: usize, _fonts: &FontSet, direct: Option<(i32, i32)>) -> Result<GlRenderer, String> {
        unsafe {
            let dpy = eglGetDisplay(EGL_DEFAULT_DISPLAY);
            if dpy.is_null() {
                return Err("eglGetDisplay".into());
            }
            let (mut maj, mut min) = (0, 0);
            if eglInitialize(dpy, &mut maj, &mut min) == 0 {
                return Err("eglInitialize".into());
            }
            // EGL 1.4 implementations advertise ES3-capable configs under the ES2 bit: try ES3 bit, then ES2 bit.
            let mut cfg: EGLConfig = std::ptr::null_mut();
            let mut n = 0;
            for renderable in [EGL_OPENGL_ES3_BIT, 0x0004] {
                let cfg_attr = [EGL_RED_SIZE, 8, EGL_GREEN_SIZE, 8, EGL_BLUE_SIZE, 8, EGL_ALPHA_SIZE, 8, EGL_SURFACE_TYPE, if direct.is_some() { 0x0001 } else { EGL_WINDOW_BIT }, EGL_RENDERABLE_TYPE, renderable, EGL_NONE];
                n = 0;
                if eglChooseConfig(dpy, cfg_attr.as_ptr(), &mut cfg, 1, &mut n) != 0 && n > 0 {
                    break;
                }
                n = 0;
            }
            if n == 0 {
                return Err("eglChooseConfig".into());
            }
            let surf = if direct.is_some() {
                // direct mode: the window is owned by an ASurfaceControl; we only need a context-current surface
                let pb = [EGL_WIDTH, 1, EGL_HEIGHT, 1, EGL_NONE];
                let s = eglCreatePbufferSurface(dpy, cfg, pb.as_ptr());
                if s == EGL_NO_SURFACE {
                    return Err(format!("eglCreatePbufferSurface err={:#x}", eglGetError()));
                }
                s
            } else {
                let s = eglCreateWindowSurface(dpy, cfg, window as *mut _, std::ptr::null());
                if s == EGL_NO_SURFACE {
                    return Err(format!("eglCreateWindowSurface err={:#x}", eglGetError()));
                }
                s
            };
            let ctx_attr = [EGL_CONTEXT_CLIENT_VERSION, 3, EGL_NONE];
            let ctx = eglCreateContext(dpy, cfg, EGL_NO_CONTEXT, ctx_attr.as_ptr());
            if ctx == EGL_NO_CONTEXT {
                return Err("eglCreateContext".into());
            }
            if eglMakeCurrent(dpy, surf, surf, ctx) == 0 {
                return Err("eglMakeCurrent".into());
            }
            eglSwapInterval(dpy, 0);
            let gl = glow::Context::from_loader_function(|s| {
                let c = CString::new(s).unwrap();
                eglGetProcAddress(c.as_ptr())
            });
            let cleanup = |e: String| -> String {
                eglMakeCurrent(dpy, EGL_NO_SURFACE, EGL_NO_SURFACE, EGL_NO_CONTEXT);
                eglDestroySurface(dpy, surf);
                eglDestroyContext(dpy, ctx);
                extern "C" {
                    fn ANativeWindow_release(w: *mut std::ffi::c_void);
                }
                ANativeWindow_release(window as *mut _);
                e
            };
            let prog = compile(&gl, VS, FS).map_err(cleanup)?;
            let tex = gl.create_texture()?;
            let ctex = gl.create_texture()?;
            let mut vaos = Vec::new();
            let mut vbos = Vec::new();
            for _ in 0..RING {
                let vao = gl.create_vertex_array()?;
                let vbo = gl.create_buffer()?;
                setup_vao(&gl, vao, vbo);
                vaos.push(vao);
                vbos.push(vbo);
            }
            gl.bind_texture(glow::TEXTURE_2D, Some(tex));
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::NEAREST as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::NEAREST as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
            // colour glyph atlas on unit 1 (allocated on the first upload)
            gl.active_texture(glow::TEXTURE1);
            gl.bind_texture(glow::TEXTURE_2D, Some(ctex));
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::NEAREST as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::NEAREST as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
            gl.active_texture(glow::TEXTURE0);
            gl.disable(glow::BLEND);
            gl.use_program(Some(prog));
            let uni = Uniforms {
                cell: gl.get_uniform_location(prog, "u_cell"),
                view: gl.get_uniform_location(prog, "u_view"),
                oy: gl.get_uniform_location(prog, "u_oy"),
                flip: gl.get_uniform_location(prog, "u_flip"),
                cursor: gl.get_uniform_location(prog, "u_cursor"),
                tex: gl.get_uniform_location(prog, "u_tex"),
                trans: gl.get_uniform_location(prog, "u_trans"),
                ctex: gl.get_uniform_location(prog, "u_ctex"),
            };
            gl.active_texture(glow::TEXTURE0);
            gl.uniform_1_i32(uni.tex.as_ref(), 0);
            gl.uniform_1_i32(uni.ctex.as_ref(), 1);
            let mut r = GlRenderer {
                dpy,
                surf,
                ctx,
                gl,
                prog,
                vaos: [vaos[0], vaos[1], vaos[2]],
                vbos: [vbos[0], vbos[1], vbos[2]],
                ring: 0,
                tex,
                ctex,
                uni,
                atlas_gen: u32::MAX,
                atlas_len: usize::MAX,
                color_gen: u32::MAX,
                color_len: usize::MAX,
                window,
                swap_start_ns: 0,
                stage_ns: [0; 5],
                direct: None,
                direct_fbos: Vec::new(),
                images: None,
            };
            if let Some((w, h)) = direct {
                let gl = &r.gl;
                let mut fbos: Vec<glow::Framebuffer> = Vec::new();
                let mut make = |image: *mut std::ffi::c_void, api: &crate::direct::Api| -> Result<(u32, u32), String> {
                    let tex = gl.create_texture()?;
                    gl.bind_texture(glow::TEXTURE_2D, Some(tex));
                    crate::direct::Direct::image_target(image, api);
                    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::NEAREST as i32);
                    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::NEAREST as i32);
                    let fbo = gl.create_framebuffer()?;
                    gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
                    gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(tex), 0);
                    let status = gl.check_framebuffer_status(glow::FRAMEBUFFER);
                    if status != glow::FRAMEBUFFER_COMPLETE {
                        return Err(format!("fbo incomplete {status:#x}"));
                    }
                    fbos.push(fbo);
                    Ok((0, 0))
                };
                let d = crate::direct::Direct::new(window as *mut _, dpy, w, h, &mut make)?;
                r.direct_fbos = fbos;
                r.direct = Some(d);
                // the atlas texture binding was clobbered above: rebind unit 0 to the atlas
                r.gl.bind_texture(glow::TEXTURE_2D, Some(r.tex));
                r.atlas_gen = u32::MAX;
            }
            r.images = match crate::gimg::ImageGl::new(&r.gl) {
                Ok(i) => Some(i),
                Err(e) => {
                    eprintln!("image pass unavailable: {e}");
                    None
                }
            };
            // the image pass bound its own state; restore the cell pass's
            r.gl.use_program(Some(r.prog));
            r.gl.bind_texture(glow::TEXTURE_2D, Some(r.tex));
            Ok(r)
        }
    }

    pub fn draw(&mut self, ib: &InstanceBuffer, atlas: &Atlas, fonts: &FontSet, pal: &Palette, quads: &[ImageQuad], w: i32, h: i32) {
        use std::mem::size_of;
        // Trust the real EGL surface size over what Java reported (they can differ right after a resize).
        let (mut ew, mut eh) = (0, 0);
        unsafe {
            eglQuerySurface(self.dpy, self.surf, EGL_WIDTH, &mut ew);
            eglQuerySurface(self.dpy, self.surf, EGL_HEIGHT, &mut eh);
        }
        let (w, h) = if ew > 0 && eh > 0 { (ew, eh) } else { (w, h) };
        let direct_idx = if let Some(d) = self.direct.as_mut() { Some(d.acquire()) } else { None };
        let (w, h) = match &self.direct { Some(d) => (d.width, d.height), None => (w, h) };
        let gl = &self.gl;
        let t0 = mono_ns();
        unsafe {
            // Rotate to the next VBO/VAO and re-specify its whole content (orphans the old storage, so the
            // driver never has to wait for the GPU to finish reading a previous frame's data).
            if let Some(i) = direct_idx {
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.direct_fbos[i]));
            }
            self.ring = (self.ring + 1) % RING;
            gl.bind_vertex_array(Some(self.vaos[self.ring]));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.vbos[self.ring]));
            let bytes = ib.instances.len() * size_of::<Instance>();
            let data = std::slice::from_raw_parts(ib.instances.as_ptr() as *const u8, bytes);
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, data, glow::STREAM_DRAW);
            let t1 = mono_ns();
            // atlas
            if self.atlas_gen != atlas.generation || self.atlas_len != atlas.len() {
                gl.bind_texture(glow::TEXTURE_2D, Some(self.tex));
                gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::R8 as i32, atlas.w as i32, atlas.h as i32, 0, glow::RED, glow::UNSIGNED_BYTE, Some(&atlas.data));
                self.atlas_gen = atlas.generation;
                self.atlas_len = atlas.len();
            }
            if direct_idx.is_some() {
                gl.bind_texture(glow::TEXTURE_2D, Some(self.tex));
            }
            if !atlas.cdata.is_empty() {
                let band = atlas.take_color_dirty();
                let n = termux_render::COLOR_ATLAS as i32;
                if self.color_gen != atlas.generation || self.color_len == usize::MAX {
                    // first use or the atlas was reset: allocate and send everything
                    gl.active_texture(glow::TEXTURE1);
                    gl.bind_texture(glow::TEXTURE_2D, Some(self.ctex));
                    gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, n, n, 0, glow::RGBA, glow::UNSIGNED_BYTE, Some(&atlas.cdata));
                    gl.active_texture(glow::TEXTURE0);
                    self.color_gen = atlas.generation;
                    self.color_len = atlas.color_len();
                } else if let Some((y0, y1)) = band {
                    // a new emoji: send only the rows that changed
                    let n4 = (n * 4) as usize;
                    gl.active_texture(glow::TEXTURE1);
                    gl.bind_texture(glow::TEXTURE_2D, Some(self.ctex));
                    gl.tex_sub_image_2d(glow::TEXTURE_2D, 0, 0, y0 as i32, n, (y1 - y0) as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(&atlas.cdata[y0 as usize * n4..y1 as usize * n4]));
                    gl.active_texture(glow::TEXTURE0);
                    self.color_len = atlas.color_len();
                }
            }
            let t2 = mono_ns();
            let bg = pal.bg;
            gl.viewport(0, 0, w, h);
            gl.clear_color((bg & 0xFF) as f32 / 255.0, ((bg >> 8) & 0xFF) as f32 / 255.0, ((bg >> 16) & 0xFF) as f32 / 255.0, 1.0);
            gl.clear(glow::COLOR_BUFFER_BIT);
            gl.uniform_2_f32(self.uni.cell.as_ref(), fonts.cell_wf, fonts.cell_h as f32);
            gl.uniform_2_f32(self.uni.view.as_ref(), w as f32, h as f32);
            gl.uniform_1_f32(self.uni.oy.as_ref(), fonts.origin_y);
            gl.uniform_1_f32(self.uni.flip.as_ref(), if direct_idx.is_some() { -1.0 } else { 1.0 });
            let cc = pal.cursor;
            gl.uniform_4_f32(self.uni.cursor.as_ref(), (cc & 0xFF) as f32 / 255.0, ((cc >> 8) & 0xFF) as f32 / 255.0, ((cc >> 16) & 0xFF) as f32 / 255.0, 1.0);
            let flip = if direct_idx.is_some() { -1.0 } else { 1.0 };
            let below = has_below_text(quads);
            let bgc = [(bg & 0xFF) as f32 / 255.0, ((bg >> 8) & 0xFF) as f32 / 255.0, ((bg >> 16) & 0xFF) as f32 / 255.0];
            if let (Some(img), false) = (self.images.as_mut(), quads.is_empty()) {
                if below {
                    img.draw(gl, quads, true, w as f32, h as f32, flip);
                    // the image pass switched program/texture: restore the cell pass
                    gl.use_program(Some(self.prog));
                    gl.bind_vertex_array(Some(self.vaos[self.ring]));
                    gl.active_texture(glow::TEXTURE0);
                    gl.bind_texture(glow::TEXTURE_2D, Some(self.tex));
                }
            }
            gl.uniform_4_f32(self.uni.trans.as_ref(), bgc[0], bgc[1], bgc[2], if below { 1.0 } else { 0.0 });
            if below {
                gl.enable(glow::BLEND);
                gl.blend_func(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA);
            }
            let t3 = mono_ns();
            gl.draw_arrays_instanced(glow::TRIANGLE_STRIP, 0, 4, ib.instances.len() as i32);
            if below {
                gl.disable(glow::BLEND);
            }
            if let (Some(img), false) = (self.images.as_mut(), quads.is_empty()) {
                img.draw(gl, quads, false, w as f32, h as f32, flip);
                gl.use_program(Some(self.prog));
                gl.bind_vertex_array(Some(self.vaos[self.ring]));
                gl.bind_texture(glow::TEXTURE_2D, Some(self.tex));
            }
            if let Some(img) = self.images.as_mut() {
                img.end_frame(gl);
            }
            let t4 = mono_ns();
            self.stage_ns = [t1 - t0, t2 - t1, t3 - t2, t4 - t3, 0];
            self.swap_start_ns = mono_ns();
            if let (Some(i), Some(d)) = (direct_idx, self.direct.as_mut()) {
                gl.flush();
                d.present(i);
                return;
            }
            eglSwapBuffers(self.dpy, self.surf);
            // Warm-up for the next frame: the first GL command after a swap dequeues the next buffer from the
            // compositor. Do that now, while the render thread is idle, instead of on the key->pixel path.
            gl.clear_color(0.0, 0.0, 0.0, 1.0);
            gl.clear(glow::COLOR_BUFFER_BIT);
        }
    }
}

impl GlRenderer {
    /// GPU pre-kick: submit the previous frame's draw again (no swap) so the GPU's clocks/pipeline are warm
    /// before the real echo frame. Non-blocking (flush only).
    pub fn warm_kick(&mut self, n: i32, w: i32, h: i32) {
        let gl = &self.gl;
        unsafe {
            gl.bind_vertex_array(Some(self.vaos[self.ring]));
            gl.viewport(0, 0, w, h);
            gl.clear(glow::COLOR_BUFFER_BIT);
            gl.draw_arrays_instanced(glow::TRIANGLE_STRIP, 0, 4, n);
            gl.flush();
        }
    }
    /// Forget what is in the atlas texture (a new atlas replaces the old one): the next draw re-uploads it.
    pub fn invalidate_atlas(&mut self) {
        self.atlas_gen = u32::MAX;
        self.atlas_len = usize::MAX;
        self.color_gen = u32::MAX;
    }

    /// The ANativeWindow this renderer draws into.
    pub fn window(&self) -> usize {
        self.window
    }

    /// True when drawing through the direct swapchain (that path owns the window and cannot be re-targeted).
    pub fn is_direct(&self) -> bool {
        self.direct.is_some()
    }

    pub fn last_error(&self) -> u32 {
        unsafe { self.gl.get_error() }
    }
}

impl Drop for GlRenderer {
    fn drop(&mut self) {
        unsafe {
            eglMakeCurrent(self.dpy, EGL_NO_SURFACE, EGL_NO_SURFACE, EGL_NO_CONTEXT);
            eglDestroySurface(self.dpy, self.surf);
            eglDestroyContext(self.dpy, self.ctx);
            if let Some(mut i) = self.images.take() {
                i.destroy(&self.gl);
            }
            let _ = (self.prog, self.tex, &self.vbos);
            extern "C" {
                fn ANativeWindow_release(w: *mut std::ffi::c_void);
            }
            ANativeWindow_release(self.window as *mut _);
        }
    }
}
