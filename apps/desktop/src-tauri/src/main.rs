#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    if std::env::args().any(|arg| arg == "--mcp") {
        if let Err(err) = hanbao_desktop_lib::mcp::run_stdio() {
            eprintln!("hanbao mcp error: {err}");
            std::process::exit(1);
        }
        return;
    }
    hanbao_desktop_lib::run();
}
