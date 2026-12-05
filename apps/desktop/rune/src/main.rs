//! `lisca-rune`: the LiSCA native shell on Rune.

#![cfg_attr(windows, windows_subsystem = "windows")]

use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    if !args.next().is_some_and(|arg| arg == "--mcp") {
        lisca_rune::run();
        return ExitCode::SUCCESS;
    }
    let with_window = match (args.next(), args.next()) {
        (None, None) => false,
        (Some(arg), None) if arg == "--window" => true,
        _ => {
            eprintln!("Usage: lisca-rune --mcp [--window]");
            return ExitCode::from(2);
        }
    };
    match lisca_rune::run_mcp(with_window) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("LiSCA MCP: {error}");
            ExitCode::FAILURE
        }
    }
}
