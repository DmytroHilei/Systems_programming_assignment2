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
    Usage(String),           // Builtin called wrongly, e.g. `cd a b`
    CommandNotFound(String), // Not a builtin and not in $PATH
    AliasLoop(String),       // Alias expands to itself
    Io(io::Error),           // Any failed system call (open, spawn, read_dir, ...)
}

impl ShellError {
    // Which $? this error gives.
    pub fn status(&self) -> i32 {
        todo!()
    }
}

// Message printed to stderr.
impl fmt::Display for ShellError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        todo!()
    }
}

// Lets `?` turn io::Error into ShellError.
impl From<io::Error> for ShellError {
    fn from(e: io::Error) -> Self {
        ShellError::Io(e)
    }
}
