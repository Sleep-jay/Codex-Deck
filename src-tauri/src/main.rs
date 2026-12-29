// Keep the portable Windows preview free of a console window too.
#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

fn main() {
    app_lib::run();
}
