// SPDX-License-Identifier: MIT

//! REPL: read a line, run it, repeat.
//!   prompt -> readline -> run_line (parse, expand, exec) -> next prompt
//! Plain std::io::stdin().read_line for now; rustyline comes in at stage 3.

// Skeleton stage: remove once the functions are written.
#![allow(dead_code, unused_variables)]

use std::env;
use std::io::{self, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use rshell::exec::{report, run_list};
use rshell::parser::parse;
use rshell::shell::Shell;

const HISTORY_FILE: &str = ".rshell_history"; // Kept in $HOME

// Runs the loop until `exit` or Ctrl-D, then exits with the shell's code.
fn main() -> ExitCode {
    // Without it the shell still works, Ctrl-C just kills it: warn and go on
    if let Err(e) = install_sigint_handler() {
        eprintln!("rshell: cannot catch Ctrl-C: {e}");
    }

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

// Signal handler for SIGINT (Ctrl-C). Empty on purpose: a caught signal no longer kills
// the shell, and there is nothing else to do. `extern "C"`: the kernel calls it like a C
// function.
extern "C" fn on_sigint(_sig: libc::c_int) {}

// Makes the shell survive Ctrl-C, while the programs it starts still die from it.
// Ctrl-C sends SIGINT to every process in the terminal's foreground group: the shell and
// the program it is waiting for. Why a handler and not SIG_IGN:
//   SIG_IGN   is inherited through exec, so `sleep 10` could not be stopped with Ctrl-C
//   handler   is reset to the default by exec (the handler's code is gone in the new
//             program), so children die as usual and only the shell survives
fn install_sigint_handler() -> io::Result<()> {
    // SAFETY: sigaction is a C call, so Rust cannot check it. It is sound here because the
    // struct is fully set up (zeroed, then the fields we need), and the handler is empty,
    // so it cannot break anything when it interrupts the program at a random point.
    unsafe {
        let mut action: libc::sigaction = std::mem::zeroed();
        // Function -> function pointer -> the integer type the C struct stores
        action.sa_sigaction = on_sigint as extern "C" fn(libc::c_int) as libc::sighandler_t;
        // SA_RESTART: a read() or wait() interrupted by Ctrl-C continues, instead of
        // failing with EINTR
        action.sa_flags = libc::SA_RESTART;
        libc::sigemptyset(&mut action.sa_mask); // Block no extra signals in the handler
        if libc::sigaction(libc::SIGINT, &action, std::ptr::null_mut()) != 0 {
            return Err(io::Error::last_os_error()); // errno as an io::Error
        }
    }
    Ok(())
}

// Parses one line and runs it. run_list stores $? itself.
// Errors are printed here or below; they never stop the REPL.
fn run_line(shell: &mut Shell, line: &str) {
    match parse(line) {
        Ok(Some(list)) => {
            run_list(&list, shell);
        }
        Ok(None) => {} // Empty line: nothing ran, $? stays as it was
        Err(e) => shell.last_status = report(&e, &mut io::stderr()), // Syntax error: 2
    }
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
