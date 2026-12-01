// SPDX-License-Identifier: MIT

//! REPL: read a line, run it, repeat.
//!   prompt -> readline -> run_line (parse, expand, exec) -> next prompt
//! Stage 1-2 can use std::io::stdin().read_line; rustyline comes in at stage 3.

// Skeleton stage: remove once the functions are written.
#![allow(dead_code, unused_variables)]

use std::env;
use std::io::{self, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use rshell::builtins::{is_builtin, run_builtin};
use rshell::error::ShellError;
use rshell::exec::report;
use rshell::shell::Shell;

const HISTORY_FILE: &str = ".rshell_history"; // Kept in $HOME

// Runs the loop until `exit` or Ctrl-D, then exits with the shell's code.
// Stage 1: plain stdin, so Ctrl-C still kills the shell (rustyline fixes that in stage 3).
fn main() -> ExitCode {
    let mut shell = Shell::new();
    let mut line = String::new(); // One buffer, reused for every line

    while shell.exit_code.is_none() {
        print!("{}", prompt(&shell));
        // stdout is flushed only at '\n', and the prompt has none: flush by hand
        if io::stdout().flush().is_err() {
            break; // Terminal is gone, nobody to talk to
        }

        line.clear(); // read_line appends, so empty it first
        match io::stdin().read_line(&mut line) {
            Ok(0) => {
                println!(); // Ctrl-D (end of input): move off the prompt line and stop
                break;
            }
            Ok(_) => run_line(&mut shell, &line),
            Err(e) => {
                eprintln!("rshell: cannot read input: {e}");
                break;
            }
        }
    }

    // `exit N` -> N, Ctrl-D -> last $?, like bash. `as u8` keeps the low 8 bits,
    // the same as the OS does (exit 256 -> 0).
    let code = shell.exit_code.unwrap_or(shell.last_status);
    ExitCode::from(code as u8)
}

// Runs one line and stores its $?.
// Stage 1: split on whitespace. Replaced by parser::parse + exec::run_list later.
fn run_line(shell: &mut Shell, line: &str) {
    let argv: Vec<String> = line.split_whitespace().map(String::from).collect();
    let Some(name) = argv.first() else {
        return; // Empty line: nothing ran, $? stays as it was
    };

    shell.last_status = if is_builtin(name) {
        run_builtin(&argv, shell, &mut io::stdout(), &mut io::stderr())
    } else {
        report(
            &ShellError::CommandNotFound(name.clone()),
            &mut io::stderr(),
        )
    };
}

// Prompt text: current folder with $HOME shown as ~, e.g. "~/dir $ ".
fn prompt(shell: &Shell) -> String {
    let cwd = match env::current_dir() {
        Ok(dir) => dir,
        Err(_) => return String::from("? $ "), // E.g. the folder was deleted under us
    };

    // strip_prefix compares whole path parts: /home/dmy is not a prefix of /home/dmytro
    let shown = match shell.get_var("HOME") {
        Some(home) if !home.is_empty() => match cwd.strip_prefix(&home) {
            Ok(rest) if rest.as_os_str().is_empty() => String::from("~"), // Exactly $HOME
            Ok(rest) => format!("~/{}", rest.display()),
            Err(_) => cwd.display().to_string(), // Outside $HOME
        },
        _ => cwd.display().to_string(), // No $HOME: full path
    };
    format!("{shown} $ ")
}

// $HOME/HISTORY_FILE, or None if $HOME is not set.
fn history_path() -> Option<PathBuf> {
    todo!()
}
