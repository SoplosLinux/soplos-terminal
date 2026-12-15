//! TEMPORARY WORKAROUND: a wrapper for `fastfetch` first in the PATH of the shells of this terminal.
//!
//! In `type: auto`, fastfetch only draws its PNG logo with the kitty graphics
//! protocol when the name of the terminal program is in a fixed list (kitty,
//! ghostty, konsole, wezterm, wayst, warp); anywhere else it falls back to
//! character art. This terminal speaks that protocol, so the wrapper asks for it.
//! A plain `fastfetch` then shows the logo at full quality.
//!
//! Remove this file once fastfetch knows `soplos-terminal` (see
//! packaging/fastfetch-recognize-soplos-terminal.patch). It touches nothing
//! outside the shells this terminal starts, and a configuration whose logo is
//! not an image is not affected (fastfetch just draws its normal logo).

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

const FASTFETCH: &str = r#"#!/bin/sh
# Written by Soplos Terminal (temporary): draws the logo of fastfetch with the kitty graphics protocol.
here=$(dirname "$0")
PATH=$(printf '%s' "$PATH" | tr ':' '\n' | grep -vxF "$here" | paste -sd: -)
export PATH
# Not a terminal (a pipe, a file) or the user already chose how to draw things: run it as it is.
[ -t 1 ] || exec fastfetch "$@"
for arg in "$@"; do
  case "$arg" in
    --logo-type|--logo-type=*|-l|--logo|--logo=*|--kitty*|--sixel*|--iterm*|--chafa*|--file*|--data*|--raw*|--json|-j|--format|--format=*|--pipe|--help|-h|--version|-v|--list-*|--print-*|--gen-config*) exec fastfetch "$@" ;;
  esac
done
exec fastfetch --logo-type kitty "$@"
"#;

/// The directory with the wrapper, created on demand. None if it cannot be made.
pub fn dir() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join("soplos-terminal").join("bin");
    fs::create_dir_all(&dir).ok()?;
    let path = dir.join("fastfetch");
    if fs::read_to_string(&path).ok().as_deref() != Some(FASTFETCH) {
        fs::write(&path, FASTFETCH).ok()?;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).ok()?;
    }
    Some(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wrapper_is_written_and_executable() {
        let dir = dir().expect("a directory for the wrapper");
        let path = dir.join("fastfetch");
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("#!/bin/sh"));
        assert!(text.contains("--logo-type kitty"));
        assert_ne!(fs::metadata(&path).unwrap().permissions().mode() & 0o111, 0);
    }
}
