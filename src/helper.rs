// SPDX-License-Identifier: MIT

//! rustyline helper (stage 3): completion, syntax highlighting, hints.
//! rustyline calls these trait methods while the user types. They only look at the text
//! of the line; nothing here runs a command.

use std::borrow::Cow;
use std::env;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use rustyline::completion::{Completer, FilenameCompleter, Pair};
use rustyline::highlight::{CmdKind, Highlighter};
use rustyline::hint::{Hinter, HistoryHinter};
use rustyline::validate::Validator;
use rustyline::{Context, Helper};

use crate::builtins::BUILTINS;
use crate::shell::is_valid_name;

// ANSI colour codes: ESC [ number m. The terminal does not print them, it changes colour.
const GREEN: &str = "\x1b[32m"; // Known command
const RED: &str = "\x1b[31m"; // Unknown command
const YELLOW: &str = "\x1b[33m"; // Quoted text
const CYAN: &str = "\x1b[36m"; // Operators | && || ; & > >>
const GREY: &str = "\x1b[90m"; // Hint from history
const RESET: &str = "\x1b[0m"; // Back to the normal colour

// Characters that end a word and start an operator. `<` is not supported by the shell,
// but the grammar treats it as an operator, so the colours do too.
const OPERATOR_CHARS: &[char] = &['|', '&', ';', '>', '<'];

// The object rustyline asks for completion, colours and hints while the user types.
pub struct ShellHelper {
    commands: Vec<String>,    // Builtins + programs in $PATH, read once at startup
    aliases: Vec<String>,     // Alias names, updated by main before every prompt
    files: FilenameCompleter, // rustyline's own file name completion
    history_hint: HistoryHinter, // rustyline's own "rest of a history line" hint
}

impl ShellHelper {
    // Collects the command names once: reading every $PATH folder on each Tab would be slow.
    pub fn new() -> Self {
        let mut commands: Vec<String> = BUILTINS.iter().map(|name| name.to_string()).collect();
        commands.extend(path_commands());
        commands.sort();
        commands.dedup(); // Same program in two $PATH folders: list it once
        Self {
            commands,
            aliases: Vec::new(),
            files: FilenameCompleter::new(),
            history_hint: HistoryHinter::new(),
        }
    }

    // Replaces the alias names (main calls this before every prompt).
    pub fn set_aliases(&mut self, aliases: Vec<String>) {
        self.aliases = aliases;
    }

    // Green or red for the first word: a builtin, alias, $PATH program or a path to a file.
    fn is_known_command(&self, word: &str) -> bool {
        if word.contains('/') {
            return Path::new(word).is_file(); // ./run.sh, /bin/ls
        }
        // commands is sorted, so binary search instead of checking every name
        self.commands
            .binary_search_by(|c| c.as_str().cmp(word))
            .is_ok()
            || self.aliases.iter().any(|a| a == word)
    }
}

// clippy asks for Default when new() takes no arguments (lint new_without_default).
impl Default for ShellHelper {
    fn default() -> Self {
        Self::new()
    }
}

// Names of all executables in the $PATH folders. Folders that cannot be read are skipped:
// a wrong $PATH entry should not stop the shell from starting.
fn path_commands() -> Vec<String> {
    let Some(path) = env::var_os("PATH") else {
        return Vec::new();
    };
    let mut names = Vec::new();
    for dir in env::split_paths(&path) {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            // Executable = any x bit set (rwxr-xr-x: 0o111 are the three x bits)
            let executable = entry
                .metadata()
                .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0);
            if let (true, Ok(name)) = (executable, entry.file_name().into_string()) {
                names.push(name);
            }
        }
    }
    names
}

// Commands starting with prefix, with a space after them (the next thing is an argument).
fn complete_command(commands: &[String], prefix: &str) -> Vec<Pair> {
    commands
        .iter()
        .filter(|name| name.starts_with(prefix))
        .map(|name| Pair {
            display: name.clone(),
            replacement: format!("{name} "),
        })
        .collect()
}

// Byte index where the word under the cursor starts.
fn word_start(line: &str, pos: usize) -> usize {
    // Operator characters and spaces are all 1 byte, so +1 is the next character
    line[..pos]
        .rfind(|c: char| c == ' ' || c == '\t' || OPERATOR_CHARS.contains(&c))
        .map_or(0, |i| i + 1)
}

// True if the word starting at `start` is a command name: first on the line, or right
// after | && || ; &.
fn is_command_position(line: &str, start: usize) -> bool {
    let before = line[..start].trim_end();
    before.is_empty() || before.ends_with(['|', '&', ';'])
}

// Tab: a command name (first word, or after | ; && || &) -> commands, any other word ->
// file names.
impl Completer for ShellHelper {
    type Candidate = Pair;

    fn complete(
        &self,
        line: &str,
        pos: usize,
        ctx: &Context<'_>,
    ) -> rustyline::Result<(usize, Vec<Pair>)> {
        let start = word_start(line, pos);
        let word = &line[start..pos];
        if is_command_position(line, start) && !word.contains('/') {
            let mut names = self.commands.clone();
            names.extend(self.aliases.iter().cloned());
            names.sort();
            names.dedup();
            return Ok((start, complete_command(&names, word)));
        }
        self.files.complete(line, pos, ctx) // ./sr<Tab>, cat RE<Tab>, cd ~/Do<Tab>
    }
}

// Length in bytes of the word at the start of `text`: up to a space or operator that is
// not inside quotes. Quotes stay part of the word, so "a b" is one word.
fn word_len(text: &str) -> usize {
    let mut quote: Option<char> = None;
    for (i, c) in text.char_indices() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if c == '\'' || c == '"' => quote = Some(c),
            None if c == ' ' || c == '\t' || OPERATOR_CHARS.contains(&c) => return i,
            None => {}
        }
    }
    text.len() // The word runs to the end (also for an unclosed quote)
}

// Adds an argument word to out, with its quoted parts in yellow.
fn paint_argument(word: &str, out: &mut String) {
    let mut quote: Option<char> = None;
    for c in word.chars() {
        match quote {
            None if c == '\'' || c == '"' => {
                quote = Some(c);
                out.push_str(YELLOW);
                out.push(c);
            }
            Some(q) if c == q => {
                quote = None;
                out.push(c);
                out.push_str(RESET);
            }
            _ => out.push(c),
        }
    }
    if quote.is_some() {
        out.push_str(RESET); // Unclosed quote: stop the colour at the end of the line
    }
}

// NAME=value before a command: not the command name itself.
fn is_assignment(word: &str) -> bool {
    word.split_once('=')
        .is_some_and(|(name, _)| is_valid_name(name))
}

// Colours: known command green, unknown red, strings yellow, operators cyan.
// This is a small scanner of its own, not the pest parser: the line is usually unfinished
// while typing (`echo "abc`), and the parser would just reject it.
impl Highlighter for ShellHelper {
    fn highlight<'l>(&self, line: &'l str, _pos: usize) -> Cow<'l, str> {
        let mut out = String::with_capacity(line.len() * 2);
        let mut rest = line;
        let mut command_next = true; // The next word is a command name
        while let Some(c) = rest.chars().next() {
            let len = if c == ' ' || c == '\t' {
                out.push(c);
                1
            } else if OPERATOR_CHARS.contains(&c) {
                // An operator: all operator characters in a row (&&, >>). In `2>` the 2 is
                // scanned as an ordinary word, and only the > is coloured
                let len = rest
                    .find(|c| !OPERATOR_CHARS.contains(&c))
                    .unwrap_or(rest.len());
                let op = &rest[..len];
                out.push_str(CYAN);
                out.push_str(op);
                out.push_str(RESET);
                // After | && || ; & comes a new command; after > comes a file name
                if !op.contains(['>', '<']) {
                    command_next = true;
                }
                len
            } else {
                let len = word_len(rest);
                let word = &rest[..len];
                if command_next && !is_assignment(word) {
                    let colour = if self.is_known_command(word) {
                        GREEN
                    } else {
                        RED
                    };
                    out.push_str(colour);
                    out.push_str(word);
                    out.push_str(RESET);
                    command_next = false;
                } else {
                    paint_argument(word, &mut out);
                }
                len
            };
            rest = &rest[len..];
        }
        Cow::Owned(out)
    }

    // The hint is grey, so it does not look like typed text.
    fn highlight_hint<'h>(&self, hint: &'h str) -> Cow<'h, str> {
        Cow::Owned(format!("{GREY}{hint}{RESET}"))
    }

    // true = redraw the line on every key, so colours update while typing.
    fn highlight_char(&self, _line: &str, _pos: usize, _kind: CmdKind) -> bool {
        true
    }
}

// Grey suggestion after the cursor: the rest of the newest history line that starts with
// what is typed. The right arrow accepts it.
impl Hinter for ShellHelper {
    type Hint = String;

    fn hint(&self, line: &str, pos: usize, ctx: &Context<'_>) -> Option<String> {
        self.history_hint.hint(line, pos, ctx)
    }
}

// Default: every line is accepted (could ask for more input on an open quote).
impl Validator for ShellHelper {}

impl Helper for ShellHelper {}

#[cfg(test)]
mod tests {
    use super::*;

    // The scanner keeps every character, only adds colour codes around them.
    #[test]
    fn highlight_keeps_text() {
        let helper = ShellHelper::new();
        let line = r#"ls -l | grep "a b" > out && X=1 nope 'q"#;
        let painted = helper.highlight(line, 0);
        let mut plain = painted.to_string();
        for code in [GREEN, RED, YELLOW, CYAN, RESET] {
            plain = plain.replace(code, "");
        }
        assert_eq!(plain, line);
        assert!(painted.contains(&format!("{GREEN}ls{RESET}")));
        assert!(painted.contains(&format!("{RED}nope{RESET}")));
    }

    // Words after an operator are command names; other words are arguments.
    #[test]
    fn command_position() {
        assert!(is_command_position("ls | gr", 5));
        assert!(!is_command_position("ls sr", 3));
        assert_eq!(word_start("cat src/ma", 10), 4);
    }
}
