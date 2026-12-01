// SPDX-License-Identifier: MIT

//! Commands the shell runs itself instead of starting a program.
//! Each takes its arguments (without the name) and where to write, and returns $?.
//! Output goes to `out`/`err`, not println!, so redirects and pipes work for them too.

use std::io::Write;
use std::path::Path;

use crate::error::ShellError;
use crate::shell::Shell;

pub const BUILTINS: &[&str] = &["alias", "cd", "exit", "export", "ls", "unalias"];

pub fn is_builtin(name: &str) -> bool {
    BUILTINS.contains(&name)
}

// Calls the builtin named argv[0]. Errors are printed to `err` here.
pub fn run_builtin(
    argv: &[String],
    shell: &mut Shell,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    todo!()
}

// cd [dir]: no argument -> $HOME.
fn cd(args: &[String], shell: &mut Shell) -> Result<i32, ShellError> {
    todo!()
}

// ls [-a] [-l] [path...]: our own listing with read_dir, not /bin/ls.
fn ls(args: &[String], out: &mut dyn Write) -> Result<i32, ShellError> {
    todo!()
}

// Prints one directory, sorted. Hidden files only with -a.
fn list_dir(
    path: &Path,
    show_hidden: bool,
    long: bool,
    out: &mut dyn Write,
) -> Result<(), ShellError> {
    todo!()
}

// exit [code]: sets shell.exit_code, the REPL stops after this line.
fn exit(args: &[String], shell: &mut Shell) -> Result<i32, ShellError> {
    todo!()
}

// alias               list all
// alias name          show one
// alias name=value    define
fn alias(args: &[String], shell: &mut Shell, out: &mut dyn Write) -> Result<i32, ShellError> {
    todo!()
}

// unalias name...
fn unalias(args: &[String], shell: &mut Shell) -> Result<i32, ShellError> {
    todo!()
}

// export NAME[=value]...
fn export(args: &[String], shell: &mut Shell) -> Result<i32, ShellError> {
    todo!()
}
