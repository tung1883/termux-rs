//! Minimal PTY spawn for Linux/Android (no-op crate on other platforms).
#![cfg(unix)]

use std::ffi::{CString, OsStr};
use std::fs::File;
use std::io;
use std::os::fd::{FromRawFd, OwnedFd, RawFd, AsRawFd, IntoRawFd};
use std::os::unix::ffi::OsStrExt;

pub struct Pty {
    master: OwnedFd,
    pub pid: libc::pid_t,
}

fn cstr(s: impl AsRef<OsStr>) -> io::Result<CString> {
    CString::new(s.as_ref().as_bytes()).map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "nul in string"))
}
fn check(r: libc::c_int) -> io::Result<libc::c_int> {
    if r < 0 { Err(io::Error::last_os_error()) } else { Ok(r) }
}

impl Pty {
    /// Spawn `program` (resolved via PATH) in a new session attached to a fresh PTY.
    /// `env` entries override the inherited environment.
    pub fn spawn(program: &str, args: &[&str], env: &[(&str, &str)], cwd: Option<&str>, cols: u16, rows: u16) -> io::Result<Pty> {
        // Everything allocated *before* fork: the child only calls async-signal-safe functions.
        let prog = cstr(program)?;
        let mut argv_c = vec![prog.clone()];
        for a in args {
            argv_c.push(cstr(a)?);
        }
        let mut argv: Vec<*const libc::c_char> = argv_c.iter().map(|c| c.as_ptr()).collect();
        argv.push(std::ptr::null());
        let mut envs: Vec<(std::ffi::OsString, std::ffi::OsString)> = std::env::vars_os().collect();
        for (k, v) in env {
            envs.retain(|(ek, _)| ek != OsStr::new(k));
            envs.push((k.into(), v.into()));
        }
        let env_c: Vec<CString> = envs
            .iter()
            .map(|(k, v)| {
                let mut b = k.as_bytes().to_vec();
                b.push(b'=');
                b.extend_from_slice(v.as_bytes());
                CString::new(b).map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "nul in env"))
            })
            .collect::<io::Result<_>>()?;
        let mut envp: Vec<*const libc::c_char> = env_c.iter().map(|c| c.as_ptr()).collect();
        envp.push(std::ptr::null());
        let cwd_c = cwd.map(cstr).transpose()?;

        unsafe {
            let m = check(libc::posix_openpt(libc::O_RDWR | libc::O_NOCTTY | libc::O_CLOEXEC))?;
            let master = OwnedFd::from_raw_fd(m);
            check(libc::grantpt(m))?;
            check(libc::unlockpt(m))?;
            let mut name = [0 as libc::c_char; 128];
            check(libc::ptsname_r(m, name.as_mut_ptr(), name.len()))?;
            let ws = libc::winsize { ws_row: rows, ws_col: cols, ws_xpixel: 0, ws_ypixel: 0 };
            check(libc::ioctl(m, libc::TIOCSWINSZ as _, &ws))?;
            // UTF-8 mode so the line discipline handles backspace over multibyte chars
            let mut t: libc::termios = std::mem::zeroed();
            if libc::tcgetattr(m, &mut t) == 0 {
                t.c_iflag |= libc::IUTF8;
                libc::tcsetattr(m, libc::TCSANOW, &t);
            }

            let pid = libc::fork();
            if pid < 0 {
                return Err(io::Error::last_os_error());
            }
            if pid == 0 {
                // child
                libc::setsid();
                let s = libc::open(name.as_ptr(), libc::O_RDWR);
                if s < 0 {
                    libc::_exit(126);
                }
                libc::ioctl(s, libc::TIOCSCTTY as _, 0);
                libc::dup2(s, 0);
                libc::dup2(s, 1);
                libc::dup2(s, 2);
                if s > 2 {
                    libc::close(s);
                }
                if let Some(d) = &cwd_c {
                    libc::chdir(d.as_ptr());
                }
                libc::execvpe(prog.as_ptr(), argv.as_ptr(), envp.as_ptr());
                libc::_exit(127);
            }
            Ok(Pty { master, pid })
        }
    }

    pub fn resize(&self, cols: u16, rows: u16) -> io::Result<()> {
        let ws = libc::winsize { ws_row: rows, ws_col: cols, ws_xpixel: 0, ws_ypixel: 0 };
        check(unsafe { libc::ioctl(self.master.as_raw_fd(), libc::TIOCSWINSZ as _, &ws) })?;
        Ok(())
    }

    fn dup(&self) -> io::Result<File> {
        let fd: RawFd = check(unsafe { libc::fcntl(self.master.as_raw_fd(), libc::F_DUPFD_CLOEXEC, 3) })?;
        Ok(unsafe { File::from_raw_fd(fd) })
    }
    pub fn reader(&self) -> io::Result<File> {
        self.dup()
    }
    pub fn writer(&self) -> io::Result<File> {
        self.dup()
    }
    pub fn raw_fd(&self) -> RawFd {
        self.master.as_raw_fd()
    }

    /// Non-blocking: Some(exit status) if the child has exited.
    pub fn try_wait(&self) -> Option<i32> {
        let mut st = 0;
        let r = unsafe { libc::waitpid(self.pid, &mut st, libc::WNOHANG) };
        if r == self.pid {
            Some(if libc::WIFEXITED(st) { libc::WEXITSTATUS(st) } else { 128 + libc::WTERMSIG(st) })
        } else {
            None
        }
    }
    pub fn kill(&self) {
        unsafe {
            libc::kill(self.pid, libc::SIGHUP);
        }
    }
    pub fn into_master_fd(self) -> RawFd {
        let pid = self.pid;
        let _ = pid;
        let fd = self.master.try_clone().map(|o| o.into_raw_fd()).unwrap_or(-1);
        std::mem::forget(self);
        fd
    }
}

impl Drop for Pty {
    fn drop(&mut self) {
        self.kill();
        let mut st = 0;
        unsafe {
            libc::waitpid(self.pid, &mut st, libc::WNOHANG);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    #[test]
    fn echo_through_pty() {
        let pty = Pty::spawn("sh", &["-c", "echo hello-pty"], &[], None, 80, 24).unwrap();
        let mut r = pty.reader().unwrap();
        let mut out = Vec::new();
        let mut buf = [0u8; 256];
        loop {
            match r.read(&mut buf) {
                Ok(0) | Err(_) => break, // EIO on Linux when the slave closes
                Ok(n) => out.extend_from_slice(&buf[..n]),
            }
        }
        assert!(String::from_utf8_lossy(&out).contains("hello-pty"));
    }

    #[test]
    fn winsize_is_applied() {
        let pty = Pty::spawn("sh", &["-c", "stty size"], &[], None, 100, 30).unwrap();
        let mut r = pty.reader().unwrap();
        let mut out = Vec::new();
        let mut buf = [0u8; 256];
        while let Ok(n) = r.read(&mut buf) {
            if n == 0 { break; }
            out.extend_from_slice(&buf[..n]);
        }
        assert!(String::from_utf8_lossy(&out).contains("30 100"));
    }
}
