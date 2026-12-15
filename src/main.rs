#![forbid(unsafe_code)]
//! SigmaOS-aliases CLI — manage shell aliases.
//!
//!   aliases list [--all]        List managed aliases (or merged with rc)
//!   aliases set NAME VALUE      Define an alias
//!   aliases unset NAME          Remove an alias
//!   aliases get NAME            Show one alias
//!   aliases install-rc          Add source line to shell rc file
//!   aliases show NAME           Print `alias name='value'` line
//!
//! Env: SIGMAOS_ALIASES_DIR, SIGMAOS_SHELL_RC.

use std::process::ExitCode;

use aliases::{install_rc_source, list, merged_with_rc, set, unset, Alias};

fn fail(msg: impl std::fmt::Display) -> ExitCode {
    eprintln!("sigmaos-aliases: {msg}");
    ExitCode::FAILURE
}

const USAGE: &str = "usage: sigmaos-aliases <command>\n\
         \n\
         commands:\n\
         \x20 list [--all]\n\
         \x20 set NAME VALUE\n\
         \x20 unset NAME\n\
         \x20 get NAME\n\
         \x20 show NAME\n\
         \x20 install-rc";

fn usage() -> ! {
    eprintln!("{USAGE}");
    std::process::exit(2);
}

fn help() -> ! {
    println!("{USAGE}");
    std::process::exit(0);
}

fn find<'a>(all: &'a [Alias], name: &str) -> Option<&'a Alias> {
    all.iter().find(|a| a.name == name)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args[0] == "-h" || args[0] == "--help" {
        help();
    }
    match args[0].as_str() {
        "list" => {
            let merged = args.iter().any(|a| a == "--all" || a == "-a");
            let result = if merged { merged_with_rc(None) } else { list() };
            match result {
                Ok(all) => {
                    for a in all {
                        println!("{}={}", a.name, a.value);
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => fail(e),
            }
        }
        "set" => {
            if args.len() < 3 {
                usage();
            }
            // VALUE may contain spaces — join remaining args.
            let value = args[2..].join(" ");
            match set(&args[1], &value) {
                Ok(()) => {
                    println!("{}={}", args[1], value);
                    ExitCode::SUCCESS
                }
                Err(e) => fail(e),
            }
        }
        "unset" | "rm" => {
            let Some(name) = args.get(1) else { usage() };
            match unset(name) {
                Ok(()) => {
                    println!("removed {}", name);
                    ExitCode::SUCCESS
                }
                Err(e) => fail(e),
            }
        }
        "get" => {
            let Some(name) = args.get(1) else { usage() };
            match merged_with_rc(None) {
                Ok(all) => match find(&all, name) {
                    Some(a) => {
                        println!("{}", a.value);
                        ExitCode::SUCCESS
                    }
                    None => fail(format_args!("alias not found: {name}")),
                },
                Err(e) => fail(e),
            }
        }
        "show" => {
            let Some(name) = args.get(1) else { usage() };
            match merged_with_rc(None) {
                Ok(all) => match find(&all, name) {
                    Some(a) => {
                        let escaped = a.value.replace('\'', "'\\''");
                        println!("alias {}='{}'", a.name, escaped);
                        ExitCode::SUCCESS
                    }
                    None => fail(format_args!("alias not found: {name}")),
                },
                Err(e) => fail(e),
            }
        }
        "install-rc" => match install_rc_source(None) {
            Ok(true) => {
                println!("installed source line into shell rc file");
                ExitCode::SUCCESS
            }
            Ok(false) => {
                println!("already installed");
                ExitCode::SUCCESS
            }
            Err(e) => fail(e),
        },
        _ => usage(),
    }
}
