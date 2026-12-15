// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // Both must run before GTK/WebKitGTK start.
    soplos_terminal_lib::configure_webkit_renderer();
    soplos_terminal_lib::fix_unreachable_input_method();
    soplos_terminal_lib::run()
}
