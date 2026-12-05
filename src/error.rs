// SPDX-License-Identifier: MIT

//! One error type for the whole shell (like error_code in ptop's status.h).
//! Functions return Result<_, ShellError>; exec turns it into a message and $?.

use std::fmt;
use std::io;

// Exit statuses, same as bash
pub const STATUS_FAILURE: i32 = 1; // General error
pub const STATUS_USAGE: i32 = 2; // Bad syntax or bad builtin arguments
pub const STATUS_NOT_EXECUTABLE: i32 = 126; // Found but cannot run
pub const STATUS_NOT_FOUND: i32 = 127; // No such command

#[derive(Debug)]
pub enum ShellError {
    Parse(String),           // The line does not match the grammar
    Usage(String),           // Builtin called wrongly, e.g. "cd: too many arguments"
    CommandNotFound(String), // Not a builtin and not in $PATH
    NotExecutable(String),   // Found, but no permission to run it
    Failure(String),         // Any other error with status 1, e.g. "alias: x: not found"
    Io(String, io::Error),   // A failed system call + what the shell was doing ("cd: nope")
}

impl ShellError {
    // Which $? this error gives.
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

// Message printed to stderr, without the "rshell: " prefix (exec::report adds it).
// Implementing Display also gives .to_string() and lets "{}" print a ShellError.
impl fmt::Display for ShellError {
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
