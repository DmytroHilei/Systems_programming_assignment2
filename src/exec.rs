// SPDX-License-Identifier: MIT

//! Runs the AST.
//!   run_list      ; && || using $?
//!   run_pipeline  one command, or several joined by pipes
//!   run_single    builtin in the shell process, or spawn a child
//! Builtins must run in the shell itself: `cd` or `export` in a child changes nothing.

use std::fs::File;
use std::io::Write;
use std::process::{Child, Command as Process, ExitStatus, Stdio};

use crate::ast::{List, Pipeline, RedirectKind};
use crate::error::ShellError;
use crate::expand::Expanded;
use crate::shell::Shell;

// Where a command's stdout and stderr go, after the redirects are opened.
struct Redirections {
    stdout: Option<File>, // None = inherit (or the pipe)
    stderr: Option<File>,
}

// Runs a whole line, stores and returns the final $?.
pub fn run_list(list: &List, shell: &mut Shell) -> i32 {
    todo!()
}

// One pipeline -> its exit status (the status of the last command).
fn run_pipeline(pipeline: &Pipeline, shell: &mut Shell) -> i32 {
    todo!()
}

// No pipes: a builtin, a bare `NAME=value`, or an external program.
fn run_single(cmd: &Expanded, shell: &mut Shell) -> Result<i32, ShellError> {
    todo!()
}

// Several commands: each child's stdout becomes the next child's stdin.
// A builtin inside a pipe (e.g. `ls | grep x`) writes into a pipe instead of stdout.
fn run_piped(cmds: &[Expanded], shell: &mut Shell) -> Result<i32, ShellError> {
    todo!()
}

// Builds the std::process::Command and starts it. Not found -> CommandNotFound.
fn spawn(cmd: &Expanded, stdin: Stdio, stdout: Stdio, shell: &Shell) -> Result<Child, ShellError> {
    todo!()
}

// Opens the files for > >> 2> 2>> &>. The last redirect of each stream wins.
fn open_redirects(redirects: &[(RedirectKind, String)]) -> Result<Redirections, ShellError> {
    todo!()
}

// Opens one file, truncating or appending.
fn open_file(path: &str, append: bool) -> Result<File, ShellError> {
    todo!()
}

// ExitStatus -> number for $?. Killed by signal N -> 128 + N, like bash.
fn status_code(status: ExitStatus) -> i32 {
    todo!()
}

// Prints the error to stderr and returns its status.
// The only place that adds the "rshell: " prefix.
pub fn report(err: &ShellError, stderr: &mut dyn Write) -> i32 {
    // If even stderr fails there is nowhere left to complain, so the result is ignored
    let _ = writeln!(stderr, "rshell: {err}");
    err.status()
}
