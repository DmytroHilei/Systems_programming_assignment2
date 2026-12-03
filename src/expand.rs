// SPDX-License-Identifier: MIT

//! AST words -> final strings for exec.
//! Order per command: aliases (first word) -> $VAR -> ~ and . -> * globbing.
//! Quoted parts are never globbed; single-quoted parts never expand $VAR (the parser
//! already stored them as Quoted).

use std::env;
use std::fs;
use std::io;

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
pub fn expand_word(word: &Word, shell: &Shell) -> Result<Vec<String>, ShellError> {
    todo!()
}

// Stage 2: one unquoted word -> ~ and . expanded, then globbed if it has * or ?.
// Later expand_word calls this for the Plain parts of a word.
pub fn expand_plain(text: &str, shell: &Shell) -> Result<Vec<String>, ShellError> {
    let text = expand_dot(&expand_tilde(text, shell));
    if text.contains(['*', '?']) {
        glob(&text)
    } else {
        Ok(vec![text])
    }
}

// "~" or "~/x" at the start -> $HOME, "$HOME/x". Anything else is left as it is.
fn expand_tilde(text: &str, shell: &Shell) -> String {
    let rest = match text.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => rest,
        _ => return text.to_string(), // No ~ at the start, or ~user (not supported)
    };
    match shell.get_var("HOME") {
        Some(home) => format!("{home}{rest}"),
        None => text.to_string(), // No $HOME: keep the ~, like bash
    }
}

// "." or "./x" at the start -> current folder, "/current/folder/x".
// ".hidden" and ".." are left alone: the OS resolves ".." itself.
fn expand_dot(text: &str) -> String {
    let rest = match text.strip_prefix('.') {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => rest,
        _ => return text.to_string(),
    };
    match env::current_dir() {
        Ok(cwd) => format!("{}{rest}", cwd.display()),
        Err(_) => text.to_string(), // Current folder was deleted: nothing to expand to
    }
}

// $NAME value, "" if unset. $? -> last status.
fn lookup_var(name: &str, shell: &Shell) -> String {
    todo!()
}

// Files matching the pattern, sorted. No match -> the pattern itself, like bash.
// Hidden files only if the pattern starts with '.'.
// Wildcards work in the last part only: "src/*.rs" yes, "*/main.rs" no.
pub fn glob(pattern: &str) -> Result<Vec<String>, ShellError> {
    // "src/*.rs" -> folder "src/" (kept in front of every match) + file pattern "*.rs"
    let (dir_prefix, file_pattern) = match pattern.rfind('/') {
        Some(i) => (&pattern[..=i], &pattern[i + 1..]),
        None => ("", pattern),
    };
    let dir = if dir_prefix.is_empty() {
        "."
    } else {
        dir_prefix
    };

    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        // No such folder: simply no match
        Err(e)
            if e.kind() == io::ErrorKind::NotFound || e.kind() == io::ErrorKind::NotADirectory =>
        {
            return Ok(vec![pattern.to_string()]);
        }
        // Anything else (permission denied, ...) is reported, not hidden as "no match"
        Err(e) => return Err(ShellError::Io(pattern.to_string(), e)),
    };

    let show_hidden = file_pattern.starts_with('.');
    let mut found = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|e| ShellError::Io(pattern.to_string(), e))?;
        // A non-UTF-8 name cannot become a String argument: skipped
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if name.starts_with('.') && !show_hidden {
            continue;
        }
        if matches(file_pattern, &name) {
            found.push(format!("{dir_prefix}{name}"));
        }
    }

    if found.is_empty() {
        return Ok(vec![pattern.to_string()]);
    }
    found.sort(); // read_dir gives no order, bash sorts
    Ok(found)
}

// Does name match pattern? * = any run of characters, ? = one character.
pub fn matches(pattern: &str, name: &str) -> bool {
    // Vec<char>, not bytes: one ? must match one letter, even a multi-byte one like 'ä'
    let pattern: Vec<char> = pattern.chars().collect();
    let name: Vec<char> = name.chars().collect();
    match_from(&pattern, &name)
}

// Recursive matcher: looks at the first pattern character and matches the rest.
fn match_from(pattern: &[char], name: &[char]) -> bool {
    match pattern.split_first() {
        None => name.is_empty(), // Pattern used up: the name must be too
        // * takes 0, 1, 2, ... characters; try each until the rest matches
        Some(('*', rest)) => (0..=name.len()).any(|skip| match_from(rest, &name[skip..])),
        // ? takes exactly one character
        Some(('?', rest)) => !name.is_empty() && match_from(rest, &name[1..]),
        // Any other character must be the same
        Some((c, rest)) => name.first() == Some(c) && match_from(rest, &name[1..]),
    }
}
