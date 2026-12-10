//! Android shell: JNI bridge, EGL/GLES3 renderer thread, PTY session.
#![cfg(target_os = "android")]

mod direct;
mod egl;
mod glr;
mod gimg;
mod termux_jni;
mod tune;

use jni::objects::{JClass, JObject, JString};
use jni::sys::{jint, jfloat};
use jni::JNIEnv;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex};
use std::time::Duration;
use termux_input::{encode_key, encode_paste, Key, KeyModes, Mods};
use termux_pty::Pty;
use termux_render::{Atlas, FontSet, InstanceBuffer, Palette, RenderCtx};
use termux_session::{Session, Staging};

#[link(name = "android")]
extern "C" {
    fn ANativeWindow_fromSurface(env: *mut jni::sys::JNIEnv, surface: jni::sys::jobject) -> *mut std::ffi::c_void;
    fn ANativeWindow_release(w: *mut std::ffi::c_void);
}

enum Cmd {
    Surface { window: usize, w: i32, h: i32 },
    Destroy,
    Quit,
}

struct Wake {
    flag: Mutex<bool>,
    cv: Condvar,
}
impl Wake {
    fn notify(&self) {
        *self.flag.lock().unwrap() = true;
        self.cv.notify_one();
    }
}

struct App {
    session: Arc<Session>,
    pty: Pty,
    wake: Arc<Wake>,
    tx: mpsc::Sender<Cmd>,
    cell_w: u32,
    cell_h: u32,
    last_dims: (usize, usize),
    ctrl: bool,
    alt: bool,
}

static APP: Mutex<Option<App>> = Mutex::new(None);
static SETUP: Mutex<Option<(String, f32)>> = Mutex::new(None);
static RUNNING: AtomicBool = AtomicBool::new(false);

fn log(msg: &str) {
    extern "C" {
        fn __android_log_write(prio: i32, tag: *const std::ffi::c_char, text: *const std::ffi::c_char) -> i32;
    }
    let t = std::ffi::CString::new("termux-rs").unwrap();
    let m = std::ffi::CString::new(msg.replace('\0', " ")).unwrap();
    unsafe { __android_log_write(4, t.as_ptr(), m.as_ptr()) };
}

#[no_mangle]
pub extern "system" fn Java_com_termuxrs_app_Native_setup(mut env: JNIEnv, _c: JClass, home: JString, font_px: jfloat) {
    let home: String = env.get_string(&home).map(|s| s.into()).unwrap_or_default();
    *SETUP.lock().unwrap() = Some((home, font_px));
}

#[no_mangle]
pub extern "system" fn Java_com_termuxrs_app_Native_surfaceChanged(env: JNIEnv, _c: JClass, surface: JObject, w: jint, h: jint) {
    let (home, px) = SETUP.lock().unwrap().clone().unwrap_or(("/data/local/tmp".into(), 36.0));
    let window = unsafe { ANativeWindow_fromSurface(env.get_raw(), surface.as_raw()) } as usize;
    if window == 0 {
        log("ANativeWindow_fromSurface failed");
        return;
    }
    let mut guard = APP.lock().unwrap();
    if guard.is_none() {
        match start_app(&home, px, w, h) {
            Ok(a) => *guard = Some(a),
            Err(e) => {
                log(&format!("start failed: {e}"));
                unsafe { ANativeWindow_release(window as *mut _) };
                return;
            }
        }
    }
    let app = guard.as_mut().unwrap();
    let cols = (w as u32 / app.cell_w).max(2) as usize;
    let rows = (h as u32 / app.cell_h).max(2) as usize;
    if (cols, rows) != app.last_dims {
        app.last_dims = (cols, rows);
        app.session.resize(cols, rows);
        let _ = app.pty.resize(cols as u16, rows as u16);
    }
    let _ = app.tx.send(Cmd::Surface { window, w, h });
    app.wake.notify();
}

#[no_mangle]
pub extern "system" fn Java_com_termuxrs_app_Native_surfaceDestroyed(_env: JNIEnv, _c: JClass) {
    if let Some(app) = APP.lock().unwrap().as_ref() {
        let _ = app.tx.send(Cmd::Destroy);
        app.wake.notify();
    }
}

fn send(app: &App, bytes: &[u8]) {
    let _ = app.session.write_input(bytes);
}

#[no_mangle]
pub extern "system" fn Java_com_termuxrs_app_Native_text(mut env: JNIEnv, _c: JClass, s: JString) {
    let s: String = env.get_string(&s).map(|s| s.into()).unwrap_or_default();
    if let Some(app) = APP.lock().unwrap().as_mut() {
        let mut mods = 0;
        if app.ctrl {
            mods |= Mods::CTRL;
        }
        if app.alt {
            mods |= Mods::ALT;
        }
        if mods != 0 && s.chars().count() == 1 {
            let c = s.chars().next().unwrap();
            send(app, &encode_key(Key::Char(c), Mods(mods), KeyModes::default()));
            app.ctrl = false;
            app.alt = false;
        } else {
            send(app, s.as_bytes());
        }
    }
}

/// key codes: 1=Enter 2=Tab 3=BackTab 4=Backspace 5=Esc 6=Up 7=Down 8=Right 9=Left 10=Home 11=End
/// 12=PgUp 13=PgDn 14=Ins 15=Del, 100+n = F(n)
#[no_mangle]
pub extern "system" fn Java_com_termuxrs_app_Native_key(_env: JNIEnv, _c: JClass, code: jint, mods: jint) {
    if let Some(app) = APP.lock().unwrap().as_mut() {
        let key = match code {
            1 => Key::Enter,
            2 => Key::Tab,
            3 => Key::BackTab,
            4 => Key::Backspace,
            5 => Key::Escape,
            6 => Key::Up,
            7 => Key::Down,
            8 => Key::Right,
            9 => Key::Left,
            10 => Key::Home,
            11 => Key::End,
            12 => Key::PageUp,
            13 => Key::PageDown,
            14 => Key::Insert,
            15 => Key::Delete,
            n if (101..=112).contains(&n) => Key::F((n - 100) as u8),
            _ => return,
        };
        let mut m = mods as u8;
        if app.ctrl {
            m |= Mods::CTRL;
        }
        if app.alt {
            m |= Mods::ALT;
        }
        app.ctrl = false;
        app.alt = false;
        let (app_cursor, kitty) = {
            let t = app.session.shared.term.lock().unwrap();
            (t.screen.modes & termux_core::screen::mode::APP_CURSOR != 0, t.screen.kitty_keyboard_flags())
        };
        send(app, &encode_key(key, Mods(m), KeyModes { app_cursor, app_keypad: false, kitty }));
    }
}

#[no_mangle]
pub extern "system" fn Java_com_termuxrs_app_Native_charKey(_env: JNIEnv, _c: JClass, cp: jint, mods: jint) {
    if let (Some(app), Some(c)) = (APP.lock().unwrap().as_ref(), char::from_u32(cp as u32)) {
        send(app, &encode_key(Key::Char(c), Mods(mods as u8), KeyModes::default()));
    }
}

/// sticky modifier toggles from the extra-keys row; which: 0=ctrl 1=alt
#[no_mangle]
pub extern "system" fn Java_com_termuxrs_app_Native_toggleMod(_env: JNIEnv, _c: JClass, which: jint) -> jint {
    if let Some(app) = APP.lock().unwrap().as_mut() {
        if which == 0 {
            app.ctrl = !app.ctrl;
            return app.ctrl as jint;
        } else {
            app.alt = !app.alt;
            return app.alt as jint;
        }
    }
    0
}

#[no_mangle]
pub extern "system" fn Java_com_termuxrs_app_Native_paste(mut env: JNIEnv, _c: JClass, s: JString) {
    let s: String = env.get_string(&s).map(|s| s.into()).unwrap_or_default();
    if let Some(app) = APP.lock().unwrap().as_ref() {
        let bracketed = app.session.shared.term.lock().unwrap().screen.modes & termux_core::screen::mode::BRACKETED_PASTE != 0;
        send(app, &encode_paste(&s, bracketed));
    }
}

fn start_app(home: &str, font_px: f32, w: i32, h: i32) -> Result<App, String> {
    let (reg, bold) = termux_render::find_system_font().ok_or("no system font")?;
    let fonts = FontSet::from_files(&reg, bold.as_deref(), font_px)?;
    let (cw, ch) = (fonts.cell_w, fonts.cell_h);
    let cols = (w as u32 / cw).max(2) as usize;
    let rows = (h as u32 / ch).max(2) as usize;

    let wake = Arc::new(Wake { flag: Mutex::new(false), cv: Condvar::new() });
    let env = [
        ("TERM", "xterm-256color"),
        ("COLORTERM", "truecolor"),
        ("HOME", home),
        ("PATH", "/system/bin:/system/xbin:/vendor/bin"),
        ("LANG", "en_US.UTF-8"),
    ];
    let pty = Pty::spawn("/system/bin/sh", &["-l"], &env, Some(home), cols as u16, rows as u16).map_err(|e| e.to_string())?;
    let w2 = wake.clone();
    let session = Arc::new(Session::start(pty.reader().map_err(|e| e.to_string())?, pty.writer().map_err(|e| e.to_string())?, cols, rows, 5000, move || w2.notify()));

    let (tx, rx) = mpsc::channel();
    let (s2, w3) = (session.clone(), wake.clone());
    std::thread::Builder::new()
        .name("termux-render".into())
        .spawn(move || render_thread(rx, s2, w3, fonts))
        .map_err(|e| e.to_string())?;
    RUNNING.store(true, Ordering::Release);
    Ok(App { session, pty, wake, tx, cell_w: cw, cell_h: ch, last_dims: (cols, rows), ctrl: false, alt: false })
}

fn render_thread(rx: mpsc::Receiver<Cmd>, session: Arc<Session>, wake: Arc<Wake>, fonts: FontSet) {
    let palette = Palette::default();
    let mut atlas = Atlas::new(1024);
    let mut ib = InstanceBuffer::default();
    let mut st = Staging::default();
    let mut gl: Option<glr::GlRenderer> = None;
    let (mut surf_w, mut surf_h) = (0, 0);
    loop {
        // wait for a wake-up; idle = blocked here (0 frames, 0 timers)
        {
            let mut f = wake.flag.lock().unwrap();
            while !*f {
                let (g, _) = wake.cv.wait_timeout(f, Duration::from_secs(3600)).unwrap();
                f = g;
            }
            *f = false;
        }
        let mut force_full = false;
        while let Ok(cmd) = rx.try_recv() {
            match cmd {
                Cmd::Surface { window, w, h } => {
                    gl = None; // drop old EGL state first
                    match glr::GlRenderer::new(window, &fonts) {
                        Ok(r) => gl = Some(r),
                        Err(e) => log(&format!("gl init failed: {e}")),
                    }
                    surf_w = w;
                    surf_h = h;
                    force_full = true;
                }
                Cmd::Destroy => gl = None,
                Cmd::Quit => return,
            }
        }
        let Some(r) = gl.as_mut() else { continue };
        if force_full {
            st = Staging::default();
            ib = InstanceBuffer::default();
            atlas = Atlas::new(1024);
            session.resize_noop_mark_dirty();
        }
        if session.snapshot(&mut st) || force_full {
            let mut cx = RenderCtx { fonts: &fonts, atlas: &mut atlas, palette: &palette, cursor_blink_on: true };
            ib.update(&st, &mut cx);
            let quads = termux_render::images::image_quads(&st.placements, fonts.cell_wf, fonts.cell_h as f32, fonts.origin_y);
            r.draw(&ib, &atlas, &fonts, &palette, &quads, surf_w, surf_h);
        }
    }
}
