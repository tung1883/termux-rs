//! Runtime-switchable latency tuning, selected by the system property `debug.termuxrs.tune` (bitmask):
//!   1 = ADPF performance-hint session for the render/reader threads (API 31)
//!   2 = pin render/reader threads to the big cores
//!   4 = GPU pre-kick on input receipt (warm the GPU before the echo frame)
//!   8 = compositor keep-alive: re-present the frame at vsync rate for ~400 ms after each input
//! Default 0 (everything off). Read once per process.
use std::ffi::{c_char, c_void, CString};
use std::sync::OnceLock;

extern "C" {
    fn __system_property_get(name: *const c_char, value: *mut c_char) -> i32;
    fn dlopen(name: *const c_char, flags: i32) -> *mut c_void;
    fn dlsym(h: *mut c_void, name: *const c_char) -> *mut c_void;
}

pub const ADPF: u32 = 1;
pub const PIN: u32 = 2;
pub const GPU_KICK: u32 = 4;
/// keep presenting (identical) frames at vsync rate for a short window after input, so the compositor stays awake
pub const KEEPALIVE: u32 = 8;
/// present through our own AHardwareBuffer swapchain + ASurfaceTransaction instead of an EGL window surface
pub const DIRECT: u32 = 16;

pub fn mask() -> u32 {
    static M: OnceLock<u32> = OnceLock::new();
    *M.get_or_init(|| {
        let mut buf = [0 as c_char; 92];
        let name = CString::new("debug.termuxrs.tune").unwrap();
        let n = unsafe { __system_property_get(name.as_ptr(), buf.as_mut_ptr()) };
        if n <= 0 {
            return 0;
        }
        let s: String = buf[..n as usize].iter().map(|&c| c as u8 as char).collect();
        s.trim().parse().unwrap_or(0)
    })
}

/// Restrict the calling thread to the big cores (cpu6/7 on MT6768). Failure is ignored.
pub fn pin_big_cores() {
    unsafe {
        let mut set: libc::cpu_set_t = std::mem::zeroed();
        libc::CPU_SET(6, &mut set);
        libc::CPU_SET(7, &mut set);
        libc::sched_setaffinity(0, std::mem::size_of::<libc::cpu_set_t>(), &set);
    }
}

pub fn tid() -> i32 {
    unsafe { libc::syscall(libc::SYS_gettid) as i32 }
}

type GetManager = unsafe extern "C" fn() -> *mut c_void;
type CreateSession = unsafe extern "C" fn(*mut c_void, *const i32, usize, i64) -> *mut c_void;
type Report = unsafe extern "C" fn(*mut c_void, i64) -> i32;

/// ADPF session for the calling thread (None if the API is missing).
pub struct Hint {
    session: *mut c_void,
    report: Report,
}
unsafe impl Send for Hint {}

impl Hint {
    pub fn for_current_thread(target_ns: i64) -> Option<Hint> {
        unsafe {
            let lib = dlopen(CString::new("libandroid.so").unwrap().as_ptr(), 2);
            if lib.is_null() {
                return None;
            }
            let sym = |n: &str| dlsym(lib, CString::new(n).unwrap().as_ptr());
            let (gm, cs, rp) = (sym("APerformanceHint_getManager"), sym("APerformanceHint_createSession"), sym("APerformanceHint_reportActualWorkDuration"));
            if gm.is_null() || cs.is_null() || rp.is_null() {
                return None;
            }
            let get_manager: GetManager = std::mem::transmute(gm);
            let create: CreateSession = std::mem::transmute(cs);
            let mgr = get_manager();
            if mgr.is_null() {
                return None;
            }
            let t = [tid()];
            let session = create(mgr, t.as_ptr(), 1, target_ns);
            if session.is_null() {
                return None;
            }
            Some(Hint { session, report: std::mem::transmute(rp) })
        }
    }
    pub fn report(&self, actual_ns: i64) {
        unsafe {
            (self.report)(self.session, actual_ns);
        }
    }
}
