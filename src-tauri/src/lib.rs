mod config;
mod env;
mod kitty;
mod pty;
mod shims;

pub use env::{configure_webkit_renderer, fix_unreachable_input_method};

use std::collections::HashMap;
use std::io::Read;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;

use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{AppHandle, Emitter, State};

use pty::Pty;

/// The shells that are open, by the id the page was given for each tab.
#[derive(Default)]
struct Sessions {
    next: AtomicU32,
    map: Mutex<HashMap<u32, Pty>>,
}

#[derive(serde::Serialize)]
struct Info {
    /// Name of the foreground process, for the title of the tab.
    process: Option<String>,
    cwd: Option<String>,
    /// A program (not the shell) is running; closing would end it.
    busy: bool,
}

/// What the page receives is a sequence of frames: `[0] text bytes` or
/// `[1] [u32 header length] [JSON header] [pixels]`, in the order they were
/// produced, so an image is drawn where the cursor was when it arrived.
struct Output {
    channel: Channel<InvokeResponseBody>,
    writer: std::fs::File,
    pending: Vec<u8>,
    open: bool,
}

impl Output {
    fn send(&mut self, frame: Vec<u8>) {
        if self.channel.send(InvokeResponseBody::Raw(frame)).is_err() {
            self.open = false;
        }
    }

    fn flush(&mut self) {
        if self.pending.is_empty() {
            return;
        }
        let mut frame = Vec::with_capacity(self.pending.len() + 1);
        frame.push(0);
        frame.append(&mut self.pending);
        self.send(frame);
    }
}

impl kitty::Sink for Output {
    fn data(&mut self, bytes: &[u8]) {
        self.pending.extend_from_slice(bytes);
    }

    fn frame(&mut self, header: String, payload: Vec<u8>) {
        self.flush();
        let mut frame = Vec::with_capacity(5 + header.len() + payload.len());
        frame.push(1);
        frame.extend_from_slice(&(header.len() as u32).to_be_bytes());
        frame.extend_from_slice(header.as_bytes());
        frame.extend_from_slice(&payload);
        self.send(frame);
    }

    fn reply(&mut self, text: &str) {
        use std::io::Write;
        let _ = self.writer.write_all(text.as_bytes());
    }
}

/// Open a shell. Its output goes to `on_data` as raw bytes, with no encoding in
/// between; `pty-exit` is emitted with the id when the shell ends.
#[tauri::command]
fn pty_open(
    app: AppHandle,
    sessions: State<Sessions>,
    on_data: Channel<InvokeResponseBody>,
    cols: u16,
    rows: u16,
    cwd: Option<String>,
    shell: Option<String>,
    run: Option<Vec<String>>,
) -> Result<u32, String> {
    let shell = pty::default_shell(shell.as_deref());
    let dir = cwd.map(PathBuf::from).filter(|p| p.is_dir());
    // `-e COMMAND` on the command line runs that command instead of the shell.
    let (program, args) = match run.as_deref() {
        Some([program, rest @ ..]) => (program.clone(), rest.to_vec()),
        _ => (shell, Vec::new()),
    };
    let (pty, mut reader) =
        Pty::spawn(&program, &args, cols.max(1), rows.max(1), dir.as_deref(), shims::dir().as_deref()).map_err(|e| e.to_string())?;

    let id = sessions.next.fetch_add(1, Ordering::Relaxed) + 1;
    sessions.map.lock().unwrap().insert(id, pty);

    // Replies to the program (answers of the graphics protocol) go to the same pty.
    let writer = reader.try_clone().map_err(|e| e.to_string())?;
    std::thread::spawn(move || {
        let mut filter = kitty::Filter::new();
        let mut sink = Output { channel: on_data, writer, pending: Vec::new(), open: true };
        let mut buf = vec![0u8; 64 * 1024];
        while sink.open {
            match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    filter.feed(&buf[..n], &mut sink);
                    sink.flush();
                }
            }
        }
        let _ = app.emit("pty-exit", id);
    });
    Ok(id)
}

#[tauri::command]
fn pty_write(sessions: State<Sessions>, id: u32, data: String) -> Result<(), String> {
    let mut map = sessions.map.lock().unwrap();
    let pty = map.get_mut(&id).ok_or("no such terminal")?;
    pty.write_all(data.as_bytes()).map_err(|e| e.to_string())
}

#[tauri::command]
fn pty_resize(sessions: State<Sessions>, id: u32, cols: u16, rows: u16) {
    if let Some(pty) = sessions.map.lock().unwrap().get(&id) {
        pty.resize(cols.max(1), rows.max(1));
    }
}

/// Close a tab: dropping the pty ends its shell.
#[tauri::command]
fn pty_close(sessions: State<Sessions>, id: u32) {
    sessions.map.lock().unwrap().remove(&id);
}

#[tauri::command]
fn pty_info(sessions: State<Sessions>, id: u32) -> Option<Info> {
    let map = sessions.map.lock().unwrap();
    let pty = map.get(&id)?;
    Some(Info { process: pty.foreground_name(), cwd: pty.cwd(), busy: pty.busy() })
}

/// Flags after which the rest of the line is the command to run (`-e` as in
/// xterm, Xfce Terminal and Ghostty; `-x` as in Xfce Terminal).
const RUN_FLAGS: [&str; 4] = ["-e", "-x", "--execute", "--command"];

/// Where the first tab starts: the folder given on the command line
/// (`--working-directory DIR`, `--working-directory=DIR`, `--cwd`, `-w` or a bare
/// path, as file managers pass it for "Open terminal here"), else the folder the
/// program was launched from, else the home directory.
/// WebGL draws black boxes behind recoloured text on virtual GPUs; the UI uses canvas there.
#[tauri::command]
fn in_vm() -> bool {
    crate::env::is_running_in_vm()
}

#[tauri::command]
fn home_dir() -> Option<String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    start_dir(&args, std::env::current_dir().ok(), std::env::var("HOME").ok())
}

/// The command to run in the first tab (`soplos-terminal -e htop`), if any.
#[tauri::command]
fn startup_command() -> Option<Vec<String>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    command_to_run(&args)
}

fn command_to_run(args: &[String]) -> Option<Vec<String>> {
    let at = args.iter().position(|a| RUN_FLAGS.contains(&a.as_str()))?;
    let mut rest: Vec<String> = args[at + 1..].to_vec();
    // `-e "htop -d 5"` or `-e "sh -c 'echo hi'"` passes one string; `-x htop -d 5` passes words.
    if rest.len() == 1 && rest[0].contains(char::is_whitespace) {
        rest = split_shell_words(&rest[0]);
    }
    if rest.is_empty() { None } else { Some(rest) }
}

fn split_shell_words(input: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    let mut in_word = false;
    let mut quote: Option<char> = None;
    let mut chars = input.chars().peekable();

    while let Some(c) = chars.next() {
        match quote {
            Some('\'') => {
                if c == '\'' {
                    quote = None;
                } else {
                    current.push(c);
                }
            }
            Some('"') => {
                if c == '"' {
                    quote = None;
                } else if c == '\\' {
                    if let Some(&next) = chars.peek() {
                        if matches!(next, '"' | '\\' | '$' | '`') {
                            current.push(chars.next().unwrap());
                            continue;
                        }
                    }
                    current.push(c);
                } else {
                    current.push(c);
                }
            }
            None => {
                if c.is_whitespace() {
                    if in_word {
                        words.push(std::mem::take(&mut current));
                        in_word = false;
                    }
                } else if c == '\'' || c == '"' {
                    quote = Some(c);
                    in_word = true;
                } else if c == '\\' {
                    if let Some(next) = chars.next() {
                        current.push(next);
                        in_word = true;
                    }
                } else {
                    current.push(c);
                    in_word = true;
                }
            }
            Some(_) => {}
        }
    }
    if in_word {
        words.push(current);
    }
    words
}

fn start_dir(args: &[String], cwd: Option<PathBuf>, home: Option<String>) -> Option<String> {
    // What follows -e is the command, not options of ours.
    let args = match args.iter().position(|a| RUN_FLAGS.contains(&a.as_str())) {
        Some(at) => &args[..at],
        None => args,
    };
    let mut asked: Option<String> = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        for flag in ["--working-directory", "--workdir", "--cwd"] {
            if let Some(v) = a.strip_prefix(&format!("{flag}=")) {
                asked = Some(v.to_string());
            }
        }
        if matches!(a.as_str(), "--working-directory" | "--workdir" | "--cwd" | "-w") {
            asked = it.next().cloned();
        } else if !a.starts_with('-') && asked.is_none() {
            asked = Some(a.clone());
        }
    }
    let asked = asked.map(|a| a.strip_prefix("file://").unwrap_or(&a).to_string());
    if let Some(dir) = asked.filter(|d| PathBuf::from(d).is_dir()) {
        return Some(dir);
    }
    // A launcher starts the program in $HOME; a file manager or a shell in the folder it shows.
    cwd.filter(|c| c.is_dir()).map(|c| c.to_string_lossy().into_owned()).or(home)
}

/// Open another window of the program, in `cwd` when it is given.
#[tauri::command]
fn new_window(cwd: Option<String>) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut cmd = std::process::Command::new(exe);
    if let Some(dir) = cwd.map(PathBuf::from).filter(|d| d.is_dir()) {
        cmd.current_dir(dir);
    }
    let mut child = cmd
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    // Reap it when the window closes, so no zombie stays behind.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// The name of the shell new tabs use when none is configured (`zsh`, `bash`), for the settings.
#[tauri::command]
fn default_shell() -> String {
    let path = pty::default_shell(None);
    path.rsplit('/').next().unwrap_or(&path).to_string()
}

#[derive(serde::Serialize)]
struct ConfigPayload {
    config: config::Config,
    exists: bool,
    path: String,
}

#[tauri::command]
fn load_config() -> ConfigPayload {
    let path = config::config_path();
    let (config, exists) = config::load_from(&path);
    ConfigPayload { config, exists, path: path.to_string_lossy().into_owned() }
}

#[tauri::command]
fn save_config(cfg: config::Config) -> Result<(), String> {
    config::save_to(&config::config_path(), &cfg)
}

#[tauri::command]
fn list_custom_themes() -> Vec<config::ColorScheme> {
    config::list_themes_in(&config::themes_dir())
}

#[tauri::command]
fn system_theme() -> String {
    config::system_theme()
}

#[tauri::command]
fn system_locale() -> String {
    config::system_locale()
}

#[tauri::command]
fn open_settings_on_start() -> bool {
    std::env::args().skip(1).any(|a| a == "--settings")
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        // No single-instance plugin: every launch opens its own window.
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .manage(Sessions::default())
        .invoke_handler(tauri::generate_handler![
            pty_open,
            pty_write,
            pty_resize,
            pty_close,
            pty_info,
            home_dir,
            in_vm,
            startup_command,
            default_shell,
            new_window,
            load_config,
            save_config,
            list_custom_themes,
            system_theme,
            system_locale,
            open_settings_on_start
        ])
        .run(tauri::generate_context!())
        .expect("error while running Soplos Terminal");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn start_dir_reads_the_folder_from_the_arguments() {
        let home = Some("/home/x".to_string());
        assert_eq!(start_dir(&args(&["--working-directory=/tmp"]), None, home.clone()).as_deref(), Some("/tmp"));
        assert_eq!(start_dir(&args(&["--working-directory", "/tmp"]), None, home.clone()).as_deref(), Some("/tmp"));
        assert_eq!(start_dir(&args(&["-w", "/tmp"]), None, home.clone()).as_deref(), Some("/tmp"));
        assert_eq!(start_dir(&args(&["file:///tmp"]), None, home.clone()).as_deref(), Some("/tmp"));
        assert_eq!(start_dir(&args(&["/tmp"]), None, home.clone()).as_deref(), Some("/tmp"));
        assert_eq!(start_dir(&args(&["/no/such/dir"]), None, home.clone()).as_deref(), Some("/home/x"));
        assert_eq!(start_dir(&[], Some(PathBuf::from("/usr")), home.clone()).as_deref(), Some("/usr"));
        // What follows -e is a command, never a folder.
        assert_eq!(start_dir(&args(&["-e", "/tmp"]), Some(PathBuf::from("/usr")), home).as_deref(), Some("/usr"));
    }

    #[test]
    fn command_to_run_follows_the_run_flag() {
        assert_eq!(command_to_run(&args(&["-e", "htop", "-d", "5"])), Some(args(&["htop", "-d", "5"])));
        assert_eq!(command_to_run(&args(&["-x", "htop"])), Some(args(&["htop"])));
        assert_eq!(command_to_run(&args(&["-e", "htop -d 5"])), Some(args(&["htop", "-d", "5"])));
        assert_eq!(
            command_to_run(&args(&["-e", "sh -c 'echo hello world'"])),
            Some(args(&["sh", "-c", "echo hello world"]))
        );
        assert_eq!(
            command_to_run(&args(&["-e", "sh -c \"echo \\\"hi\\\"\""])),
            Some(args(&["sh", "-c", "echo \"hi\""]))
        );
        assert_eq!(command_to_run(&args(&["--working-directory=/tmp", "-e", "ls"])), Some(args(&["ls"])));
        assert_eq!(command_to_run(&args(&["/tmp"])), None);
        assert_eq!(command_to_run(&args(&["-e"])), None);
    }
}
