//! Direct swapchain: render into our own AHardwareBuffers (EGLImage-backed FBOs) and present them with
//! ASurfaceTransaction (API 29+), bypassing EGL's window-surface BufferQueue and eglSwapBuffers.
//! All entry points are resolved with dlsym so the crate still links against API 24.
#![allow(non_snake_case, non_camel_case_types)]
use crate::egl::*;
use std::ffi::{c_char, c_void, CString};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

extern "C" {
    fn dlopen(name: *const c_char, flags: i32) -> *mut c_void;
    fn dlsym(h: *mut c_void, name: *const c_char) -> *mut c_void;
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct AHBDesc {
    width: u32,
    height: u32,
    layers: u32,
    format: u32,
    usage: u64,
    stride: u32,
    rfu0: u32,
    rfu1: u64,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct ARect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

type OnComplete = extern "C" fn(*mut c_void, *mut c_void);

pub struct Api {
    ahb_allocate: extern "C" fn(*const AHBDesc, *mut *mut c_void) -> i32,
    ahb_release: extern "C" fn(*mut c_void),
    sc_create: extern "C" fn(*mut c_void, *const c_char) -> *mut c_void,
    sc_release: extern "C" fn(*mut c_void),
    tx_create: extern "C" fn() -> *mut c_void,
    tx_delete: extern "C" fn(*mut c_void),
    tx_apply: extern "C" fn(*mut c_void),
    tx_set_buffer: extern "C" fn(*mut c_void, *mut c_void, *mut c_void, i32),
    tx_set_visibility: extern "C" fn(*mut c_void, *mut c_void, i8),
    tx_set_transparency: extern "C" fn(*mut c_void, *mut c_void, i8),
    tx_set_geometry: extern "C" fn(*mut c_void, *mut c_void, *const ARect, *const ARect, i32),
    tx_set_on_complete: extern "C" fn(*mut c_void, *mut c_void, OnComplete),
    stats_prev_release_fence: extern "C" fn(*mut c_void, *mut c_void) -> i32,
    get_native_client_buffer: extern "C" fn(*mut c_void) -> *mut c_void,
    create_image: extern "C" fn(EGLDisplay, EGLContext, u32, *mut c_void, *const i32) -> *mut c_void,
    destroy_image: extern "C" fn(EGLDisplay, *mut c_void) -> u32,
    image_target_texture: extern "C" fn(u32, *mut c_void),
    create_sync: extern "C" fn(EGLDisplay, u32, *const i32) -> *mut c_void,
    dup_fence_fd: extern "C" fn(EGLDisplay, *mut c_void) -> i32,
    destroy_sync: extern "C" fn(EGLDisplay, *mut c_void) -> u32,
}

unsafe fn sym<T>(lib: *mut c_void, name: &str) -> Result<T, String> {
    let p = dlsym(lib, CString::new(name).unwrap().as_ptr());
    if p.is_null() {
        return Err(format!("missing symbol {name}"));
    }
    Ok(std::mem::transmute_copy(&p))
}
unsafe fn egl_sym<T>(name: &str) -> Result<T, String> {
    let p = eglGetProcAddress(CString::new(name).unwrap().as_ptr());
    if p.is_null() {
        return Err(format!("missing EGL/GL entry {name}"));
    }
    Ok(std::mem::transmute_copy(&p))
}

impl Api {
    unsafe fn load() -> Result<Api, String> {
        let android = dlopen(CString::new("libandroid.so").unwrap().as_ptr(), 2);
        let nw = dlopen(CString::new("libnativewindow.so").unwrap().as_ptr(), 2);
        if android.is_null() || nw.is_null() {
            return Err("libandroid/libnativewindow not available".into());
        }
        Ok(Api {
            ahb_allocate: sym(nw, "AHardwareBuffer_allocate")?,
            ahb_release: sym(nw, "AHardwareBuffer_release")?,
            sc_create: sym(android, "ASurfaceControl_createFromWindow")?,
            sc_release: sym(android, "ASurfaceControl_release")?,
            tx_create: sym(android, "ASurfaceTransaction_create")?,
            tx_delete: sym(android, "ASurfaceTransaction_delete")?,
            tx_apply: sym(android, "ASurfaceTransaction_apply")?,
            tx_set_buffer: sym(android, "ASurfaceTransaction_setBuffer")?,
            tx_set_visibility: sym(android, "ASurfaceTransaction_setVisibility")?,
            tx_set_transparency: sym(android, "ASurfaceTransaction_setBufferTransparency")?,
            tx_set_geometry: sym(android, "ASurfaceTransaction_setGeometry")?,
            tx_set_on_complete: sym(android, "ASurfaceTransaction_setOnComplete")?,
            stats_prev_release_fence: sym(android, "ASurfaceTransactionStats_getPreviousReleaseFenceFd")?,
            get_native_client_buffer: egl_sym("eglGetNativeClientBufferANDROID")?,
            create_image: egl_sym("eglCreateImageKHR")?,
            destroy_image: egl_sym("eglDestroyImageKHR")?,
            image_target_texture: egl_sym("glEGLImageTargetTexture2DOES")?,
            create_sync: egl_sym("eglCreateSyncKHR")?,
            dup_fence_fd: egl_sym("eglDupNativeFenceFDANDROID")?,
            destroy_sync: egl_sym("eglDestroySyncKHR")?,
        })
    }
}

const N: usize = 3;

struct Shared {
    free: Mutex<[bool; N]>,
    cv: Condvar,
}

struct CbCtx {
    shared: Arc<Shared>,
    sc: *mut c_void,
    prev: Option<usize>,
    api: *const Api,
    /// CLOCK_MONOTONIC ns when the compositor reported this transaction's frame as latched (latency probe)
    #[allow(dead_code)]
    tag: u64,
}

extern "C" fn on_complete(ctx: *mut c_void, stats: *mut c_void) {
    // SAFETY: ctx is the Box<CbCtx> leaked in `present` for exactly this transaction.
    let ctx = unsafe { Box::from_raw(ctx as *mut CbCtx) };
    let api = unsafe { &*ctx.api };
    if let Some(prev) = ctx.prev {
        let fd = (api.stats_prev_release_fence)(stats, ctx.sc);
        if fd >= 0 {
            // wait for the compositor to stop reading the previous buffer (bounded)
            let mut p = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
            unsafe {
                libc::poll(&mut p, 1, 50);
                libc::close(fd);
            }
        }
        ctx.shared.free.lock().unwrap()[prev] = true;
        ctx.shared.cv.notify_all();
    }
}

pub struct Buf {
    ahb: *mut c_void,
    image: *mut c_void,
    pub tex: u32,
    pub fbo: u32,
}

pub struct Direct {
    api: Box<Api>,
    dpy: EGLDisplay,
    sc: *mut c_void,
    pub bufs: Vec<Buf>,
    cur: usize,
    last: Option<usize>,
    shared: Arc<Shared>,
    pub width: i32,
    pub height: i32,
    first: bool,
}

unsafe impl Send for Direct {}

impl Direct {
    /// Requires a current GLES 3 context. `window` = ANativeWindow* of the SurfaceView.
    pub unsafe fn new(window: *mut c_void, dpy: EGLDisplay, w: i32, h: i32, gen_fbo: &mut dyn FnMut(*mut c_void, &Api) -> Result<(u32, u32), String>) -> Result<Direct, String> {
        let api = Box::new(Api::load()?);
        let sc = (api.sc_create)(window, CString::new("termux-rs-direct").unwrap().as_ptr());
        if sc.is_null() {
            return Err("ASurfaceControl_createFromWindow failed".into());
        }
        let mut bufs = Vec::new();
        for _ in 0..N {
            let desc = AHBDesc { width: w as u32, height: h as u32, layers: 1, format: 1, usage: (1 << 8) | (1 << 9) | (1 << 11), ..Default::default() };
            let mut ahb: *mut c_void = std::ptr::null_mut();
            let rc = (api.ahb_allocate)(&desc, &mut ahb);
            if rc != 0 || ahb.is_null() {
                return Err(format!("AHardwareBuffer_allocate rc={rc}"));
            }
            let client = (api.get_native_client_buffer)(ahb);
            let attrs = [0x30D2i32, 1, EGL_NONE]; // EGL_IMAGE_PRESERVED_KHR = TRUE
            let image = (api.create_image)(dpy, EGL_NO_CONTEXT, 0x3140, client, attrs.as_ptr());
            if image.is_null() {
                return Err(format!("eglCreateImageKHR failed err={:#x}", eglGetError()));
            }
            let (tex, fbo) = gen_fbo(image, &api)?;
            bufs.push(Buf { ahb, image, tex, fbo });
        }
        let shared = Arc::new(Shared { free: Mutex::new([true; N]), cv: Condvar::new() });
        Ok(Direct { api, dpy, sc, bufs, cur: 0, last: None, shared, width: w, height: h, first: true })
    }

    pub fn image_target(api_img: *mut c_void, api: &Api) {
        (api.image_target_texture)(0x0DE1, api_img);
    }

    /// Index of a free buffer to render into (waits briefly for a release).
    pub fn acquire(&mut self) -> usize {
        let mut free = self.shared.free.lock().unwrap();
        for _ in 0..N {
            self.cur = (self.cur + 1) % N;
            if free[self.cur] {
                free[self.cur] = false;
                return self.cur;
            }
        }
        // none free: wait for a release (bounded), then take any
        let (g, _) = self.shared.cv.wait_timeout_while(free, Duration::from_millis(30), |f| !f.iter().any(|&b| b)).unwrap();
        free = g;
        for i in 0..N {
            if free[i] {
                free[i] = false;
                self.cur = i;
                return i;
            }
        }
        self.cur = (self.cur + 1) % N;
        self.cur
    }

    /// Submit buffer `idx` (already rendered + flushed). Returns after queueing the transaction.
    pub unsafe fn present(&mut self, idx: usize) {
        let api = &*self.api;
        let sync = (api.create_sync)(self.dpy, 0x3144, std::ptr::null());
        // the fence fd only exists after the GL commands are flushed
        let fence_fd = if sync.is_null() { -1 } else { (api.dup_fence_fd)(self.dpy, sync) };
        if !sync.is_null() {
            (api.destroy_sync)(self.dpy, sync);
        }
        let tx = (api.tx_create)();
        (api.tx_set_buffer)(tx, self.sc, self.bufs[idx].ahb, fence_fd);
        if self.first {
            let src = ARect { left: 0, top: 0, right: self.width, bottom: self.height };
            (api.tx_set_geometry)(tx, self.sc, &src, &src, 0);
            (api.tx_set_transparency)(tx, self.sc, 2); // opaque
            (api.tx_set_visibility)(tx, self.sc, 1); // show
            self.first = false;
        }
        let ctx = Box::new(CbCtx { shared: self.shared.clone(), sc: self.sc, prev: self.last, api: &*self.api as *const Api, tag: 0 });
        (api.tx_set_on_complete)(tx, Box::into_raw(ctx) as *mut c_void, on_complete);
        (api.tx_apply)(tx);
        (api.tx_delete)(tx);
        self.last = Some(idx);
    }
}

impl Drop for Direct {
    fn drop(&mut self) {
        unsafe {
            let api = &*self.api;
            for b in &self.bufs {
                (api.destroy_image)(self.dpy, b.image);
                (api.ahb_release)(b.ahb);
            }
            (api.sc_release)(self.sc);
        }
    }
}

