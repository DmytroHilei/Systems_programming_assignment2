// SPDX-License-Identifier: MIT

//! AST words -> final strings for exec.
//! Order per command: aliases (first word) -> $VAR -> ~ and . -> * globbing.
//! Quoted parts are never globbed; single-quoted parts never expand $VAR (the parser
//! already stored them as Quoted).

use crate::ast::{Command, RedirectKind, Word};
use crate::error::ShellError;
use crate::shell::Shell;

// A command ready to run: only plain strings left.
#[derive(Debug, PartialEq)]
pub struct Expanded {
    pub assignments: Vec<(String, String)>,
    pub argv: Vec<String>, // argv[0] = command name
    pub redirects: Vec<(RedirectKind, String)>,
}

// Expands a whole command.
pub fn expand_command(cmd: &Command, shell: &Shell) -> Result<Expanded, ShellError> {
    todo!()
}

// Replaces the first word if it is an alias, again and again.
// Remembers the names already used, so `alias ls='ls -a'` does not loop forever.
pub fn expand_aliases(cmd: &Command, shell: &Shell) -> Result<Command, ShellError> {
    todo!()
}

// One word -> one or more strings (a glob can match many files).
pub fn expand_word(word: &Word, shell: &Shell) -> Vec<String> {
    todo!()
}

// "~" or "~/x" at the start -> $HOME, "~/x".
fn expand_tilde(text: &str, shell: &Shell) -> String {
    todo!()
}

// "." or "./x" at the start -> current directory.
fn expand_dot(text: &str) -> String {
    todo!()
}

// $NAME value, "" if unset. $? -> last status.
fn lookup_var(name: &str, shell: &Shell) -> String {
    todo!()
}

// Files matching the pattern, sorted. No match -> the pattern itself, like bash.
// Hidden files only if the pattern starts with '.'.
pub fn glob(pattern: &str) -> Vec<String> {
    todo!()
}

// Does name match pattern? * = any run of characters, ? = one character.
pub fn matches(pattern: &str, name: &str) -> bool {
    todo!()
}
