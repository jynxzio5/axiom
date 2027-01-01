//! The `axiom` command.

mod build;

use axiom_diagnostics::{render_json, render_text};
use build::Problem;
use std::process::{Command, ExitCode};

const HELP: &str = "\
The Axiom compiler (alpha)

  axiom check <file.ax>             find mistakes
  axiom build <file.ax>             write build/<file>.exe next to the program
  axiom run <file.ax> [arguments]   build the program and start it

  --json                            write the messages as JSON, before the file name
  --version                         show the version
";

const WRONG_USE: u8 = 2;

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    let command = if args.is_empty() { String::new() } else { args.remove(0) };
    match command.as_str() {
        "check" | "build" | "run" => {}
        "--version" => {
            println!("axiom {}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        "" | "help" | "--help" => {
            print!("{HELP}");
            return ExitCode::SUCCESS;
        }
        other => {
            eprintln!("error: there is no command `{other}`\n\n{HELP}");
            return ExitCode::from(WRONG_USE);
        }
    }
    let json = args.first().is_some_and(|a| a == "--json");
    if json {
        args.remove(0);
    }
    if args.is_empty() || (command != "run" && args.len() > 1) {
        eprintln!("error: write `axiom {command} <file.ax>`\n\n{HELP}");
        return ExitCode::from(WRONG_USE);
    }
    let file = args.remove(0);
    let result = if command == "check" { build::check(&file).map(|_| None) } else { build::build(&file).map(Some) };
    match result {
        Err(problem) => {
            match problem {
                Problem::Messages(sources, messages) if json => println!("{}", render_json(&sources, &messages)),
                Problem::Messages(sources, messages) => eprint!("{}", render_text(&sources, &messages)),
                Problem::Other(text) => eprintln!("error: {text}"),
            }
            ExitCode::FAILURE
        }
        Ok(program) => {
            if json {
                println!("[]");
            }
            match program {
                Some(program) if command == "run" => match Command::new(&program).args(&args).status() {
                    Ok(status) => std::process::exit(status.code().unwrap_or(1)),
                    Err(error) => {
                        eprintln!("error: {} can't be started: {error}", program.display());
                        ExitCode::FAILURE
                    }
                },
                _ => ExitCode::SUCCESS,
            }
        }
    }
}
