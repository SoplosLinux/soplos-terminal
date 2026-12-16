mod config;
mod engine;
mod env;
mod kitty;
mod pty;
mod shims;
mod vt;

pub use env::{configure_webkit_renderer, fix_unreachable_input_method};

use std::collections::HashMap;
use std::io::Read;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{AppHandle, Emitter, State};

use pty::Pty;

/// The shells that are open, by the id the page was given for each tab.
#[derive(Default)]
struct Sessions {
    next: AtomicU32,
    map: Mutex<HashMap<u32, Pty>>,
    /// The screen of each shell, when the terminal emulator of this program draws it.
    engines: Mutex<HashMap<u32, Arc<Mutex<engine::Engine>>>>,
}

#[derive(serde::Serialize)]
struct Info {
    /// Name of the foreground process, for the title of the tab.
    process: Option<String>,
    cwd: Option<String>,
    /// A program (not the shell) is running; closing would end it.
    busy: bool,
}

/// Open a shell. Its screen is kept by the terminal emulator of this program, and `on_data`
/// gets what changed after each read (see `engine`); `pty-exit` is emitted with the id when
/// the shell ends.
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
    scrollback: Option<u32>,
    cell_w: Option<u32>,
    cell_h: Option<u32>,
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
    let engine = Arc::new(Mutex::new(engine::Engine::new(
        on_data,
        writer,
        cols.max(1) as usize,
        rows.max(1) as usize,
        scrollback.unwrap_or(10_000) as usize,
        (cell_w.unwrap_or(8), cell_h.unwrap_or(16)),
    )));
    sessions.engines.lock().unwrap().insert(id, engine.clone());
    std::thread::spawn(move || {
        let mut filter = kitty::Filter::new();
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    let mut e = engine.lock().unwrap();
                    filter.feed(&buf[..n], &mut *e);
                    e.flush();
                    if !e.open {
                        break;
                    }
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
fn pty_resize(sessions: State<Sessions>, id: u32, cols: u16, rows: u16, cell_w: Option<u32>, cell_h: Option<u32>) {
    // The screen first, so the program redraws on a screen of the new size.
    if let Some(engine) = sessions.engines.lock().unwrap().get(&id) {
        let mut e = engine.lock().unwrap();
        let cell = e.emu.term.cell_pixels();
        e.resize(cols.max(1) as usize, rows.max(1) as usize, (cell_w.unwrap_or(cell.0), cell_h.unwrap_or(cell.1)));
    }
    if let Some(pty) = sessions.map.lock().unwrap().get(&id) {
        pty.resize(cols.max(1), rows.max(1));
    }
}

/// Show a note of this program on the screen of a shell (not sent to the shell).
#[tauri::command]
fn pty_print(sessions: State<Sessions>, id: u32, text: String) {
    if let Some(engine) = sessions.engines.lock().unwrap().get(&id) {
        let mut e = engine.lock().unwrap();
        e.emu.feed(text.as_bytes());
        e.flush();
    }
}

/// Clear the screen and the scrollback, keeping the prompt line.
#[tauri::command]
fn pty_clear(sessions: State<Sessions>, id: u32) {
    if let Some(engine) = sessions.engines.lock().unwrap().get(&id) {
        let mut e = engine.lock().unwrap();
        e.emu.term.clear_keeping_prompt();
        e.flush();
    }
}

/// Close a tab: dropping the pty ends its shell.
#[tauri::command]
fn pty_close(sessions: State<Sessions>, id: u32) {
    sessions.map.lock().unwrap().remove(&id);
    sessions.engines.lock().unwrap().remove(&id);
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
            pty_print,
            pty_clear,
            pty_info,
            home_dir,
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
