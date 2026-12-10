//! Android-only feasibility probe: can this device allocate AHardwareBuffers for front-buffer rendering?
//! Front-buffer rendering (AHARDWAREBUFFER_USAGE_FRONT_BUFFER, API 33) lets the display read the buffer we draw into
//! directly, bypassing the BufferQueue/SurfaceFlinger latch pipeline.
#[cfg(target_os = "android")]
fn main() {
    use std::ffi::{c_void, CString};
    #[repr(C)]
    #[derive(Default, Clone, Copy)]
    struct Desc {
        width: u32,
        height: u32,
        layers: u32,
        format: u32,
        usage: u64,
        stride: u32,
        rfu0: u32,
        rfu1: u64,
    }
    extern "C" {
        fn dlopen(name: *const std::ffi::c_char, flags: i32) -> *mut c_void;
        fn dlsym(h: *mut c_void, name: *const std::ffi::c_char) -> *mut c_void;
    }
    unsafe {
        let lib = dlopen(CString::new("libnativewindow.so").unwrap().as_ptr(), 2);
        if lib.is_null() {
            println!("libnativewindow.so not available");
            return;
        }
        let sym = |n: &str| dlsym(lib, CString::new(n).unwrap().as_ptr());
        let alloc: extern "C" fn(*const Desc, *mut *mut c_void) -> i32 = std::mem::transmute(sym("AHardwareBuffer_allocate"));
        let release: extern "C" fn(*mut c_void) = std::mem::transmute(sym("AHardwareBuffer_release"));
        let is_sup = sym("AHardwareBuffer_isSupported");
        const SAMPLED: u64 = 1 << 8;
        const COLOR_OUT: u64 = 1 << 9;
        const OVERLAY: u64 = 1 << 11;
        const FRONT: u64 = 1 << 32;
        let cases: [(&str, u64); 4] = [
            ("GPU color output + sampled (normal)", COLOR_OUT | SAMPLED),
            ("+ composer overlay", COLOR_OUT | SAMPLED | OVERLAY),
            ("+ FRONT_BUFFER", COLOR_OUT | SAMPLED | FRONT),
            ("+ FRONT_BUFFER + overlay", COLOR_OUT | SAMPLED | OVERLAY | FRONT),
        ];
        for (name, usage) in cases {
            let d = Desc { width: 720, height: 1600, layers: 1, format: 1 /* R8G8B8A8_UNORM */, usage, ..Default::default() };
            let supported = if is_sup.is_null() {
                -1
            } else {
                let f: extern "C" fn(*const Desc) -> i32 = std::mem::transmute(is_sup);
                f(&d)
            };
            let mut buf: *mut c_void = std::ptr::null_mut();
            let rc = alloc(&d, &mut buf);
            println!("{name:40} isSupported={supported:2} allocate rc={rc} {}", if rc == 0 { "OK" } else { "FAILED" });
            if rc == 0 {
                release(buf);
            }
        }
    }
}
#[cfg(not(target_os = "android"))]
fn main() {
    eprintln!("android only");
}
