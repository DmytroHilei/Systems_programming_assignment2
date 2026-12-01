// SPDX-License-Identifier: MIT

//! rustyline helper (stage 3): completion, syntax highlighting, hints.
//! rustyline calls these trait methods while the user types.

use std::borrow::Cow;

use rustyline::completion::{Completer, Pair};
use rustyline::highlight::{CmdKind, Highlighter};
use rustyline::hint::Hinter;
use rustyline::validate::Validator;
use rustyline::{Context, Helper};

pub struct ShellHelper {
    commands: Vec<String>, // Builtins + programs in $PATH, read once at startup
}

impl ShellHelper {
    pub fn new() -> Self {
        todo!()
    }
}

// Names of all executables in the $PATH directories, sorted, no duplicates.
fn path_commands() -> Vec<String> {
    todo!()
}

// Commands starting with prefix.
fn complete_command(commands: &[String], prefix: &str) -> Vec<Pair> {
    todo!()
}

// Files in the directory part of prefix, starting with the file part.
fn complete_path(prefix: &str) -> Vec<Pair> {
    todo!()
}

// Tab: first word -> commands, any other word -> file names.
impl Completer for ShellHelper {
    type Candidate = Pair;

    fn complete(
        &self,
        line: &str,
        pos: usize,
        ctx: &Context<'_>,
    ) -> rustyline::Result<(usize, Vec<Pair>)> {
        todo!()
    }
}

// Colours: known command green, unknown red, strings yellow, operators cyan.
impl Highlighter for ShellHelper {
    fn highlight<'l>(&self, line: &'l str, pos: usize) -> Cow<'l, str> {
        todo!()
    }

    // true = redraw the line on every key, so colours update while typing.
    fn highlight_char(&self, line: &str, pos: usize, kind: CmdKind) -> bool {
        todo!()
    }
}

// Grey suggestion after the cursor, e.g. the rest of a history entry.
impl Hinter for ShellHelper {
    type Hint = String;

    fn hint(&self, line: &str, pos: usize, ctx: &Context<'_>) -> Option<String> {
        todo!()
    }
}

// Default: every line is accepted (could ask for more input on an open quote).
impl Validator for ShellHelper {}

impl Helper for ShellHelper {}
