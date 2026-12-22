#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod drop_target;
mod engine;
mod model;
mod native;
mod selftest;
mod theme;
mod util;
mod youtube;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--selftest") {
        let code = selftest::run_all();
        std::process::exit(code);
    }
    if args.iter().any(|a| a == "--native-host") {
        native::run_host();
        return;
    }
    app::run(args);
}