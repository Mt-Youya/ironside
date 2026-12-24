//! Zero-dependency workspace orchestrator CLI (`release` and `package` subcommands).
//!
//! - `cargo release <version> [--dry-run] [--push]`
//! - `cargo xtask package <target> --name <AppName> --bin <bin_name> --version <semver> ...`

mod package;
mod release;

use std::env;
use std::process::ExitCode;

use package::{PackageCommand, parse_package_args, print_package_help, run_package};
use release::version::{CliCommand, parse_args};
use release::{print_help, run_release};

fn print_root_help() {
    print_help();
    println!("\n---\n");
    print_package_help();
}

fn main() -> ExitCode {
    let raw_args: Vec<String> = env::args().skip(1).collect();
    if raw_args.is_empty() || matches!(raw_args[0].as_str(), "-h" | "--help") {
        print_root_help();
        return ExitCode::SUCCESS;
    }

    if raw_args[0] == "package" {
        return match parse_package_args(&raw_args[1..]) {
            Ok(PackageCommand::Help) => {
                print_package_help();
                ExitCode::SUCCESS
            }
            Ok(PackageCommand::Run(args)) => match run_package(&args) {
                Ok(()) => ExitCode::SUCCESS,
                Err(err) => {
                    eprintln!("\n[打包中止] {err}");
                    ExitCode::FAILURE
                }
            },
            Err(msg) => {
                eprintln!("参数错误: {msg}\n");
                print_package_help();
                ExitCode::from(2)
            }
        };
    }

    let cmd = match parse_args(&raw_args) {
        Ok(cmd) => cmd,
        Err(msg) => {
            eprintln!("参数错误: {msg}\n");
            print_root_help();
            return ExitCode::from(2);
        }
    };

    match cmd {
        CliCommand::Help => {
            print_root_help();
            ExitCode::SUCCESS
        }
        CliCommand::Release(args) => match run_release(&args) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("\n[发布中止] {err}");
                ExitCode::FAILURE
            }
        },
    }
}
