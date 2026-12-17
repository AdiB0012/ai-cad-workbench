// A release build on Windows opens no console window beside the app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use acw_app::startup::StartClock;

fn main() {
    // NF-06: the start clock runs from here until the UI reports ready.
    let clock = StartClock::start();
    let code = acw_app::run(clock, std::env::args().skip(1));
    std::process::exit(code);
}
