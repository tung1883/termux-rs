//! Minimal raw EGL bindings (libEGL is a system library on Android).
#![allow(non_camel_case_types, non_snake_case)]
use std::ffi::{c_char, c_void};

pub type EGLDisplay = *mut c_void;
pub type EGLSurface = *mut c_void;
pub type EGLContext = *mut c_void;
pub type EGLConfig = *mut c_void;
pub type EGLint = i32;

pub const EGL_DEFAULT_DISPLAY: *mut c_void = std::ptr::null_mut();
pub const EGL_NO_CONTEXT: EGLContext = std::ptr::null_mut();
pub const EGL_NO_SURFACE: EGLSurface = std::ptr::null_mut();
pub const EGL_RED_SIZE: EGLint = 0x3024;
pub const EGL_GREEN_SIZE: EGLint = 0x3023;
pub const EGL_BLUE_SIZE: EGLint = 0x3022;
pub const EGL_ALPHA_SIZE: EGLint = 0x3021;
pub const EGL_SURFACE_TYPE: EGLint = 0x3033;
pub const EGL_WINDOW_BIT: EGLint = 0x0004;
pub const EGL_RENDERABLE_TYPE: EGLint = 0x3040;
pub const EGL_OPENGL_ES3_BIT: EGLint = 0x0040;
pub const EGL_NONE: EGLint = 0x3038;
pub const EGL_CONTEXT_CLIENT_VERSION: EGLint = 0x3098;
pub const EGL_WIDTH: EGLint = 0x3057;
pub const EGL_HEIGHT: EGLint = 0x3056;

#[link(name = "EGL")]
extern "C" {
    pub fn eglGetDisplay(id: *mut c_void) -> EGLDisplay;
    pub fn eglInitialize(d: EGLDisplay, major: *mut EGLint, minor: *mut EGLint) -> u32;
    pub fn eglChooseConfig(d: EGLDisplay, attribs: *const EGLint, configs: *mut EGLConfig, size: EGLint, num: *mut EGLint) -> u32;
    pub fn eglCreateWindowSurface(d: EGLDisplay, c: EGLConfig, win: *mut c_void, attribs: *const EGLint) -> EGLSurface;
    pub fn eglCreatePbufferSurface(d: EGLDisplay, c: EGLConfig, attribs: *const EGLint) -> EGLSurface;
    pub fn eglCreateContext(d: EGLDisplay, c: EGLConfig, share: EGLContext, attribs: *const EGLint) -> EGLContext;
    pub fn eglMakeCurrent(d: EGLDisplay, draw: EGLSurface, read: EGLSurface, ctx: EGLContext) -> u32;
    pub fn eglSwapBuffers(d: EGLDisplay, s: EGLSurface) -> u32;
    pub fn eglSwapInterval(d: EGLDisplay, interval: EGLint) -> u32;
    pub fn eglDestroySurface(d: EGLDisplay, s: EGLSurface) -> u32;
    pub fn eglDestroyContext(d: EGLDisplay, c: EGLContext) -> u32;
    pub fn eglTerminate(d: EGLDisplay) -> u32;
    pub fn eglGetProcAddress(name: *const c_char) -> *const c_void;
    pub fn eglQuerySurface(d: EGLDisplay, s: EGLSurface, attr: EGLint, v: *mut EGLint) -> u32;
    pub fn eglGetError() -> EGLint;
}
