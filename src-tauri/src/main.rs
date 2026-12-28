#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() -> std::process::ExitCode {
    wtfsonos_app::run(std::env::args().skip(1))
}
