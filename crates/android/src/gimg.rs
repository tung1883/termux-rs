//! GLES image pass: textured quads for kitty-graphics / sixel placements. One small program, one draw call per
//! quad (a screen holds a handful of images), straight-alpha blending. Textures are cached by the image's
//! serial and evicted when unused for a while or when the cache grows past its budget.
use glow::HasContext;
use std::collections::HashMap;
use termux_render::images::ImageQuad;

const VS: &str = r#"#version 300 es
precision highp float;
uniform vec4 u_rect;   // x, y, w, h in pixels
uniform vec4 u_uv;     // u0, v0, u1, v1
uniform vec2 u_view;
uniform float u_flip;
out vec2 v_uv;
void main(){
  vec2 corner = vec2(float(gl_VertexID & 1), float((gl_VertexID >> 1) & 1));
  vec2 pos = u_rect.xy + corner * u_rect.zw;
  gl_Position = vec4(pos.x / u_view.x * 2.0 - 1.0, (1.0 - pos.y / u_view.y * 2.0) * u_flip, 0.0, 1.0);
  v_uv = mix(u_uv.xy, u_uv.zw, corner);
}"#;

const FS: &str = r#"#version 300 es
precision mediump float;
in vec2 v_uv;
uniform sampler2D u_img;
out vec4 o;
void main(){ o = texture(u_img, v_uv); }"#;

struct Entry {
    tex: glow::Texture,
    bytes: usize,
    last_used: u64,
}

pub struct ImageGl {
    prog: glow::Program,
    vao: glow::VertexArray,
    rect: Option<glow::UniformLocation>,
    uv: Option<glow::UniformLocation>,
    view: Option<glow::UniformLocation>,
    flip: Option<glow::UniformLocation>,
    img: Option<glow::UniformLocation>,
    cache: HashMap<u64, Entry>,
    bytes: usize,
    frame: u64,
    max_tex: i32,
}

/// Textures unused for this many frames are dropped; the cache is also bounded by bytes.
const IDLE_FRAMES: u64 = 600;
const BUDGET: usize = 192 * 1024 * 1024;

impl ImageGl {
    pub fn new(gl: &glow::Context) -> Result<ImageGl, String> {
        unsafe {
            let prog = gl.create_program()?;
            let mut shaders = Vec::new();
            for (kind, src) in [(glow::VERTEX_SHADER, VS), (glow::FRAGMENT_SHADER, FS)] {
                let s = gl.create_shader(kind)?;
                gl.shader_source(s, src);
                gl.compile_shader(s);
                if !gl.get_shader_compile_status(s) {
                    return Err(format!("image shader: {}", gl.get_shader_info_log(s)));
                }
                gl.attach_shader(prog, s);
                shaders.push(s);
            }
            gl.link_program(prog);
            if !gl.get_program_link_status(prog) {
                return Err(format!("image program: {}", gl.get_program_info_log(prog)));
            }
            for s in shaders {
                gl.detach_shader(prog, s);
                gl.delete_shader(s);
            }
            let vao = gl.create_vertex_array()?;
            Ok(ImageGl {
                rect: gl.get_uniform_location(prog, "u_rect"),
                uv: gl.get_uniform_location(prog, "u_uv"),
                view: gl.get_uniform_location(prog, "u_view"),
                flip: gl.get_uniform_location(prog, "u_flip"),
                img: gl.get_uniform_location(prog, "u_img"),
                prog,
                vao,
                cache: HashMap::new(),
                bytes: 0,
                frame: 0,
                max_tex: gl.get_parameter_i32(glow::MAX_TEXTURE_SIZE),
            })
        }
    }

    fn texture_for(&mut self, gl: &glow::Context, q: &ImageQuad) -> Option<glow::Texture> {
        let serial = q.image.serial;
        if let Some(e) = self.cache.get_mut(&serial) {
            e.last_used = self.frame;
            return Some(e.tex);
        }
        let (w, h) = (q.image.width as i32, q.image.height as i32);
        if w > self.max_tex || h > self.max_tex {
            return None; // larger than the GPU can sample; skip rather than corrupt
        }
        unsafe {
            let tex = gl.create_texture().ok()?;
            gl.bind_texture(glow::TEXTURE_2D, Some(tex));
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
            gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, w, h, 0, glow::RGBA, glow::UNSIGNED_BYTE, Some(&q.image.rgba));
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
            let bytes = q.image.rgba.len();
            self.bytes += bytes;
            self.cache.insert(serial, Entry { tex, bytes, last_used: self.frame });
            Some(tex)
        }
    }

    /// Draw the quads below the text (`below`) or above it. Leaves GL state as the cell pass expects it.
    pub fn draw(&mut self, gl: &glow::Context, quads: &[ImageQuad], below: bool, view_w: f32, view_h: f32, flip: f32) {
        if !quads.iter().any(|q| (q.z < 0) == below) {
            return;
        }
        unsafe {
            gl.use_program(Some(self.prog));
            gl.bind_vertex_array(Some(self.vao));
            gl.enable(glow::BLEND);
            gl.blend_func(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA);
            gl.active_texture(glow::TEXTURE0);
            gl.uniform_1_i32(self.img.as_ref(), 0);
            gl.uniform_2_f32(self.view.as_ref(), view_w, view_h);
            gl.uniform_1_f32(self.flip.as_ref(), flip);
            for q in quads.iter().filter(|q| (q.z < 0) == below) {
                let Some(tex) = self.texture_for(gl, q) else { continue };
                gl.bind_texture(glow::TEXTURE_2D, Some(tex));
                gl.uniform_4_f32(self.rect.as_ref(), q.x, q.y, q.w, q.h);
                gl.uniform_4_f32(self.uv.as_ref(), q.u0, q.v0, q.u1, q.v1);
                gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
            }
            gl.disable(glow::BLEND);
        }
    }

    /// Call once per frame after both passes: ages the cache.
    pub fn end_frame(&mut self, gl: &glow::Context) {
        self.frame += 1;
        if self.cache.is_empty() {
            return;
        }
        let frame = self.frame;
        let mut evict: Vec<u64> = self.cache.iter().filter(|(_, e)| frame - e.last_used > IDLE_FRAMES).map(|(&k, _)| k).collect();
        if self.bytes > BUDGET {
            // over budget: also drop the least recently used until under
            let mut rest: Vec<(u64, u64)> = self.cache.iter().filter(|(k, _)| !evict.contains(k)).map(|(&k, e)| (e.last_used, k)).collect();
            rest.sort();
            let mut total = self.bytes - evict.iter().map(|k| self.cache[k].bytes).sum::<usize>();
            for (last, k) in rest {
                if total <= BUDGET || last == frame - 1 {
                    break; // never evict what this frame just drew
                }
                total -= self.cache[&k].bytes;
                evict.push(k);
            }
        }
        for k in evict {
            if let Some(e) = self.cache.remove(&k) {
                self.bytes -= e.bytes;
                unsafe { gl.delete_texture(e.tex) };
            }
        }
    }

    pub fn cached_bytes(&self) -> usize {
        self.bytes
    }

    pub fn destroy(&mut self, gl: &glow::Context) {
        unsafe {
            for (_, e) in self.cache.drain() {
                gl.delete_texture(e.tex);
            }
            gl.delete_vertex_array(self.vao);
            gl.delete_program(self.prog);
        }
        self.bytes = 0;
    }
}
