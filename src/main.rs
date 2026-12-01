// SPDX-License-Identifier: MIT

//! REPL: read a line, run it, repeat.
//!   prompt -> readline -> run_line (parse, expand, exec) -> next prompt
//! Stage 1-2 can use std::io::stdin().read_line; rustyline comes in at stage 3.

// Skeleton stage: remove once the functions are written.
#![allow(dead_code, unused_variables)]

use std::path::PathBuf;

use rshell::shell::Shell;

const HISTORY_FILE: &str = ".rshell_history"; // Kept in $HOME

// Sets up the editor and the shell, runs the loop, saves history.
// Ctrl-C: drop the current line, keep going. Ctrl-D: exit like `exit`.
fn main() {
    todo!()
}

// Parses and runs one line.
// Errors are printed to stderr and stored in $?, they never stop the REPL.
fn run_line(shell: &mut Shell, line: &str) {
    todo!()
}

// Prompt text, e.g. "~/dir $ ".
fn prompt(shell: &Shell) -> String {
    todo!()
}

// $HOME/HISTORY_FILE, or None if $HOME is not set.
fn history_path() -> Option<PathBuf> {
    todo!()
}
