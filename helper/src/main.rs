use std::path::Path;
use std::process::ExitCode;

use hdi_helper::config::{CliOutcome, Config};

fn main() -> ExitCode {
    let args = std::env::args_os().skip(1);
    match Config::load(Some(Path::new("hdi.toml")), args) {
        Ok(CliOutcome::Help(text)) => {
            print!("{text}");
            ExitCode::SUCCESS
        }
        Ok(CliOutcome::Run(config)) => {
            println!("{}", config.format_summary());
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("hdi-helper configuration error: {err}");
            ExitCode::FAILURE
        }
    }
}
