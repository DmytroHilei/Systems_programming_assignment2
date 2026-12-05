// SPDX-License-Identifier: MIT

//! AST words -> final strings for exec.
//! Per command: aliases on the first word, then every word on its own:
//!   only unquoted text (ls, *.rs, ~/x)   ~ and . at the start, then * ? globbing
//!   anything else ("a b", $X, a"b")      parts glued together, $X replaced, no globbing
//! Single-quoted text never has $X replaced: the parser already stored '$X' as Quoted.

use std::env;
use std::fs;
use std::io;

use crate::ast::{Command, RedirectKind, Word, WordPart};
use crate::error::ShellError;
use crate::parser::parse;
use crate::shell::Shell;

// A command ready to run: only plain strings left.
#[derive(Debug, PartialEq)]
pub struct Expanded {
    pub assignments: Vec<(String, String)>,
    pub argv: Vec<String>, // argv[0] = command name
    pub redirects: Vec<(RedirectKind, String)>,
}

// Expands a whole command: aliases first, then every word.
pub fn expand_command(cmd: &Command, shell: &Shell) -> Result<Expanded, ShellError> {
    let cmd = expand_aliases(cmd, shell)?;
    let mut argv = Vec::new();
    for word in &cmd.words {
        argv.extend(expand_word(word, shell)?); // One word can become many (*.rs) or none
    }

    // A value is one string even if it has spaces or a * (like bash: X=*.rs keeps the *)
    let mut assignments = Vec::new();
    for (name, value) in &cmd.assignments {
        assignments.push((name.clone(), expand_parts(value, shell)));
    }

    // A file name must be exactly one word: `> *.rs` matching two files is an error
    let mut redirects = Vec::new();
    for redirect in &cmd.redirects {
        let target = match expand_word(&redirect.target, shell)?.as_slice() {
            [one] => one.clone(),
            _ => return Err(ShellError::Failure(String::from("ambiguous redirect"))),
        };
        redirects.push((redirect.kind, target));
    }

    Ok(Expanded {
        assignments,
        argv,
        redirects,
    })
}

// Replaces the first word if it is an alias, again and again (`alias l=ll`, `alias
// ll='ls -l'`). Only the first word, like bash, and only if it has no quotes: `'ls'`
// skips the alias. Remembers the names already used, so `alias ls='ls -a'` stops after
// one step and runs the real ls, and `alias a=b`, `alias b=a` cannot loop forever.
fn expand_aliases(cmd: &Command, shell: &Shell) -> Result<Command, ShellError> {
    let mut cmd = cmd.clone();
    let mut used: Vec<String> = Vec::new();
    while let Some(name) = first_plain_word(&cmd) {
        if used.contains(&name) {
            break;
        }
        let Some(value) = shell.get_alias(&name) else {
            break;
        };
        let alias_cmd = parse_alias(&name, value)?;
        // splice: replace the first word with the alias's words, keep the rest
        cmd.words.splice(0..1, alias_cmd.words);
        cmd.redirects.extend(alias_cmd.redirects); // alias quiet='cmd 2> /dev/null'
        // Assignments in the alias text (`alias x='A=1 cmd'`) are dropped: not supported
        used.push(name);
    }
    Ok(cmd)
}

// The first word, if it is exactly one unquoted part (`ls`, not `'ls'` or `$X`).
// Returns an owned String: the caller changes cmd.words afterwards.
fn first_plain_word(cmd: &Command) -> Option<String> {
    match cmd.words.first()?.parts.as_slice() {
        [WordPart::Plain(name)] => Some(name.clone()),
        _ => None,
    }
}

// Parses an alias value with the same grammar as a typed line. Only one simple command
// is supported: `alias x='a | b'` would need the alias text spliced into the line.
fn parse_alias(name: &str, value: &str) -> Result<Command, ShellError> {
    let Some(list) = parse(value)? else {
        // alias x='': the command just disappears
        return Ok(Command {
            assignments: Vec::new(),
            words: Vec::new(),
            redirects: Vec::new(),
        });
    };
    match list.first.commands.as_slice() {
        [cmd] if list.rest.is_empty() && !list.first.background => Ok(cmd.clone()),
        _ => Err(ShellError::Failure(format!(
            "{name}: aliases with | ; && || & are not supported"
        ))),
    }
}

// One word -> zero or more strings (a glob can match many files).
//   only unquoted text      ~ . * like stage 2:     *.rs     -> a.rs b.rs
//   anything quoted or $    parts glued, no glob:   "*".rs   -> *.rs
//   unquoted $X that is empty -> no argument at all, "$X" -> one empty argument
fn expand_word(word: &Word, shell: &Shell) -> Result<Vec<String>, ShellError> {
    if let [WordPart::Plain(text)] = word.parts.as_slice() {
        return expand_plain(text, shell);
    }
    let text = expand_parts(word, shell);
    let quoted = word.parts.iter().any(|p| matches!(p, WordPart::Quoted(_)));
    if text.is_empty() && !quoted {
        return Ok(Vec::new());
    }
    Ok(vec![text])
}

// Glues the parts of a word into one string, with $VARs replaced by their values.
fn expand_parts(word: &Word, shell: &Shell) -> String {
    let mut text = String::new();
    for part in &word.parts {
        match part {
            WordPart::Plain(s) | WordPart::Quoted(s) => text.push_str(s),
            WordPart::Var(name) => text.push_str(&lookup_var(name, shell)),
        }
    }
    text
}

// One word of only unquoted text -> ~ and . expanded, then globbed if it has * or ?.
// Only words with no quotes and no $ get here (see expand_word).
fn expand_plain(text: &str, shell: &Shell) -> Result<Vec<String>, ShellError> {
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
    match name {
        "?" => return shell.last_status.to_string(),
        // $!: newest background job's process ID, "" before the first one
        "!" => {
            return shell
                .last_background_pid
                .map(|pid| pid.to_string())
                .unwrap_or_default();
        }
        _ => {}
    }
    shell.get_var(name).unwrap_or_default() // Unset -> "", like bash
}

// Files matching the pattern, sorted. No match -> the pattern itself, like bash.
// Hidden files only if the pattern starts with '.'.
// Wildcards work in the last part only: "src/*.rs" yes, "*/main.rs" no.
fn glob(pattern: &str) -> Result<Vec<String>, ShellError> {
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
fn matches(pattern: &str, name: &str) -> bool {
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
