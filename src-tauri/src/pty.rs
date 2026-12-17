//! Pseudo-terminal: opens a pty pair, starts the shell on the slave side and
//! gives back the master for reading and writing. Written directly on the
//! system calls, no PTY crate.

use std::fs::File;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};

pub struct Pty {
    master: File,
    child: Child,
}

fn set_cloexec(fd: i32) {
    // SAFETY: plain fcntl calls on a descriptor this module owns.
    unsafe {
        let flags = libc::fcntl(fd, libc::F_GETFD);
        libc::fcntl(fd, libc::F_SETFD, flags | libc::FD_CLOEXEC);
    }
}

fn winsize(cols: u16, rows: u16) -> libc::winsize {
    libc::winsize { ws_row: rows, ws_col: cols, ws_xpixel: 0, ws_ypixel: 0 }
}

impl Pty {
    /// Start `shell` on a new pty. Returns the pty and a reader for its
    /// output; the reader is meant to be moved to its own thread.
    pub fn spawn(shell: &str, args: &[String], cols: u16, rows: u16, cwd: Option<&Path>, path_prefix: Option<&Path>) -> io::Result<(Pty, File)> {
        let mut master: i32 = -1;
        let mut slave: i32 = -1;
        let ws = winsize(cols, rows);
        // SAFETY: both out pointers are valid; name and termios are null.
        let rc = unsafe {
            libc::openpty(&mut master, &mut slave, std::ptr::null_mut(), std::ptr::null(), &ws)
        };
        if rc != 0 {
            return Err(io::Error::last_os_error());
        }
        set_cloexec(master);
        set_cloexec(slave);
        // SAFETY: openpty returned these descriptors and nothing else owns them.
        let master = unsafe { OwnedFd::from_raw_fd(master) };
        let slave = unsafe { OwnedFd::from_raw_fd(slave) };

        let mut cmd = Command::new(shell);
        cmd.args(args)
            .stdin(Stdio::from(slave.try_clone()?))
            .stdout(Stdio::from(slave.try_clone()?))
            .stderr(Stdio::from(slave))
            .env("TERM", "xterm-256color")
            .env("COLORTERM", "truecolor")
            .env("TERM_PROGRAM", "soplos-terminal")
            .env("TERM_PROGRAM_VERSION", env!("CARGO_PKG_VERSION"));
        // This terminal always decodes UTF-8; if the session left LANG/LC_ALL as
        // C/POSIX (or unset), the shell counts multi-byte characters (such as
        // prompt symbols) as multiple columns and misplaces the cursor.
        let is_c_locale = |val: &str| val.is_empty() || val == "C" || val == "POSIX";
        if std::env::var("LANG").map(|v| is_c_locale(&v)).unwrap_or(true) {
            cmd.env("LANG", "C.UTF-8");
        }
        if std::env::var("LC_ALL").map(|v| is_c_locale(&v)).unwrap_or(false) {
            cmd.env("LC_ALL", "C.UTF-8");
        }
        if let Some(dir) = cwd {
            cmd.current_dir(dir);
        }
        // Directory searched first for commands (see shims.rs).
        if let Some(prefix) = path_prefix {
            let mut paths = vec![prefix.to_path_buf()];
            if let Some(old) = std::env::var_os("PATH") {
                paths.extend(std::env::split_paths(&old));
            }
            if let Ok(joined) = std::env::join_paths(paths) {
                cmd.env("PATH", joined);
            }
        }
        // SAFETY: only async-signal-safe calls (setsid, ioctl) run between
        // fork and exec.
        unsafe {
            cmd.pre_exec(|| {
                if libc::setsid() < 0 {
                    return Err(io::Error::last_os_error());
                }
                if libc::ioctl(0, libc::TIOCSCTTY as _, 0) < 0 {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let child = cmd.spawn()?;

        let reader = File::from(master.try_clone()?);
        Ok((Pty { master: File::from(master), child }, reader))
    }

    pub fn write_all(&mut self, bytes: &[u8]) -> io::Result<()> {
        use std::io::Write;
        self.master.write_all(bytes)
    }

    pub fn resize(&self, cols: u16, rows: u16) {
        let ws = winsize(cols, rows);
        // SAFETY: TIOCSWINSZ with a valid winsize on the master descriptor.
        unsafe {
            libc::ioctl(self.master.as_raw_fd(), libc::TIOCSWINSZ as _, &ws);
        }
    }

    /// Working directory of the shell, read from /proc.
    pub fn cwd(&self) -> Option<String> {
        std::fs::read_link(format!("/proc/{}/cwd", self.child.id()))
            .ok()
            .map(|p| p.to_string_lossy().into_owned())
    }

    /// A program other than the shell itself is running in the foreground.
    pub fn busy(&self) -> bool {
        // SAFETY: tcgetpgrp on the master descriptor.
        let pgid = unsafe { libc::tcgetpgrp(self.master.as_raw_fd()) };
        pgid > 0 && pgid as u32 != self.child.id()
    }

    /// Name of the foreground process of the terminal, for the tab title.
    pub fn foreground_name(&self) -> Option<String> {
        // SAFETY: tcgetpgrp on the master descriptor.
        let pgid = unsafe { libc::tcgetpgrp(self.master.as_raw_fd()) };
        if pgid <= 0 {
            return None;
        }
        let comm = std::fs::read_to_string(format!("/proc/{pgid}/comm")).ok()?;
        Some(comm.trim().to_string())
    }
}

impl Drop for Pty {
    fn drop(&mut self) {
        // The shell gets SIGHUP when the master closes; reap it so no zombie
        // stays behind.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Resolve the user's shell: the configured one (a path, or just `bash` / `zsh`),
/// `$SHELL`, or `/bin/sh`.
pub fn default_shell(configured: Option<&str>) -> String {
    if let Some(s) = configured.map(str::trim).filter(|s| !s.is_empty()) {
        return find(s).unwrap_or_else(|| s.to_string());
    }
    if let Ok(s) = std::env::var("SHELL") {
        if !s.is_empty() {
            return s;
        }
    }
    "/bin/sh".to_string()
}

/// A plain name such as `zsh` becomes its full path; a path is kept as it is.
fn find(name: &str) -> Option<String> {
    if name.contains('/') {
        return None;
    }
    let mut dirs: Vec<std::path::PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    dirs.extend(["/usr/bin", "/bin"].map(std::path::PathBuf::from));
    dirs.into_iter().map(|d| d.join(name)).find(|p| p.is_file()).map(|p| p.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    #[test]
    fn shell_echoes_through_the_pty() {
        let (mut pty, mut reader) = Pty::spawn("/bin/sh", &[], 80, 24, None, None).unwrap();
        pty.write_all(b"echo soplos-$((20+22))\nexit\n").unwrap();
        let mut out = Vec::new();
        let mut buf = [0u8; 4096];
        while let Ok(n) = reader.read(&mut buf) {
            if n == 0 {
                break;
            }
            out.extend_from_slice(&buf[..n]);
        }
        assert!(String::from_utf8_lossy(&out).contains("soplos-42"));
    }

    #[test]
    fn a_plain_shell_name_is_resolved() {
        assert!(default_shell(Some("sh")).ends_with("/sh"));
        assert_eq!(default_shell(Some("/bin/sh")), "/bin/sh");
    }

    #[test]
    fn runs_a_command_instead_of_the_shell() {
        let args = vec!["-c".to_string(), "echo run-$((1+2))".to_string()];
        let (_pty, mut reader) = Pty::spawn("/bin/sh", &args, 80, 24, None, None).unwrap();
        let mut out = Vec::new();
        let mut buf = [0u8; 4096];
        while let Ok(n) = reader.read(&mut buf) {
            if n == 0 {
                break;
            }
            out.extend_from_slice(&buf[..n]);
        }
        assert!(String::from_utf8_lossy(&out).contains("run-3"));
    }
}
