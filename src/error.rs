// SPDX-License-Identifier: MIT

//! One error type for the whole shell (like error_code in ptop's status.h).
//!
//!   cd(..) -> Err(Io("cd: /no", NotFound)) -> exec::report
//!     -> prints "rshell: cd: /no: No such file or directory (os error 2)"   (Display)
//!     -> returns 1                                                         (status)

use std::fmt;
use std::io;

// Exit statuses, same as bash.
pub const STATUS_FAILURE: i32 = 1; // General error
pub const STATUS_USAGE: i32 = 2; // Bad syntax or bad builtin arguments
pub const STATUS_NOT_EXECUTABLE: i32 = 126; // Found but cannot run
pub const STATUS_NOT_FOUND: i32 = 127; // No such command

// Each variant: message text (and the io error for Io). Example message after "rshell: ".
#[derive(Debug)]
pub enum ShellError {
    Parse(String),           // `ls |` -> "syntax error: unexpected end of line"
    Usage(String),           // Builtin called wrongly, e.g. "cd: too many arguments"
    CommandNotFound(String), // `nosuch` -> "nosuch: command not found"
    NotExecutable(String),   // Found, but no permission to run it -> "x: permission denied"
    Failure(String),         // Any other error with status 1, e.g. "alias: x: not found"
    Io(String, io::Error),   // A failed system call + what the shell was doing ("cd: nope")
}

impl ShellError {
    // Which $? this error gives:   Parse, Usage -> 2   CommandNotFound -> 127
    //                               NotExecutable -> 126   Failure, Io -> 1
    // No `_ =>` arm: adding a variant without a status is a compile error.
    pub fn status(&self) -> i32 {
        match self {
            ShellError::Parse(_) | ShellError::Usage(_) => STATUS_USAGE,
            ShellError::CommandNotFound(_) => STATUS_NOT_FOUND,
            ShellError::NotExecutable(_) => STATUS_NOT_EXECUTABLE,
            ShellError::Failure(_) | ShellError::Io(_, _) => STATUS_FAILURE,
        }
    }
}

// The message, without the "rshell: " prefix (exec::report adds it).
//   CommandNotFound("nosuch")   -> "nosuch: command not found"
//   Io("cd: /no", err)          -> "cd: /no: No such file or directory (os error 2)"
// Implementing Display also gives .to_string() and lets "{}" print a ShellError.
impl fmt::Display for ShellError {
    // Formatter: where write! sends the text (a String, stderr, ...). <'_>: it holds a
    // reference, so it has a lifetime; '_ lets the compiler fill it in
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ShellError::Parse(msg) => write!(f, "syntax error: {msg}"),
            ShellError::Usage(msg) => write!(f, "{msg}"),
            ShellError::CommandNotFound(name) => write!(f, "{name}: command not found"),
            ShellError::NotExecutable(name) => write!(f, "{name}: permission denied"),
            ShellError::Failure(msg) => write!(f, "{msg}"),
            ShellError::Io(context, err) => write!(f, "{context}: {err}"),
        }
    }
}
