// SPDX-License-Identifier: MIT

//! State that lives as long as the shell: variables, aliases, last exit status,
//! background jobs.
//! Exported variables are passed to children with Command::envs instead of
//! std::env::set_var, which is unsafe in edition 2024.

use std::collections::{HashMap, HashSet};
use std::env;
use std::process::Child;

// A background pipeline started with `&`.
pub struct Job {
    pub id: usize,            // The [1] in "[1] 12345"
    pub children: Vec<Child>, // Every process of the pipeline (waited for by reap_jobs or `wait`)
    pub command: String,      // Text for "[1] Done  sleep 5"
}

// Everything the shell remembers between lines. Created once in main and passed down as
// &mut Shell to every function that changes it (no global state).
pub struct Shell {
    vars: HashMap<String, String>, // NAME=value, visible only inside the shell
    exported: HashSet<String>,     // Names from `export`, also go to children
    // Names removed with `unset` that are still in the shell's own environment (which it
    // never changes, see the top of the file): hidden from lookups and from children
    removed: HashSet<String>,
    aliases: HashMap<String, String>, // alias name -> replacement text
    pub last_status: i32,             // $?
    pub exit_code: Option<i32>,       // Some(code) once `exit` ran: the REPL stops
    pub jobs: Vec<Job>,               // Background jobs still running (or not yet reaped)
    pub interactive: bool,            // A person at a terminal: print job messages
    pub last_background_pid: Option<u32>, // $!: process ID of the newest background job
}

impl Shell {
    // Empty state, $? = 0.
    // Struct literal: every field must be given, the compiler checks none is forgotten.
    // The collections allocate nothing until the first insert.
    pub fn new() -> Self {
        Self {
            vars: HashMap::new(),
            exported: HashSet::new(),
            removed: HashSet::new(),
            aliases: HashMap::new(),
            last_status: 0,  // Nothing has run yet, so "success"
            exit_code: None, // Keep running until `exit` sets Some(code)
            jobs: Vec::new(),
            interactive: false,        // main sets it when stdin is a terminal
            last_background_pid: None, // No background job yet: $! is empty
        }
    }

    // $NAME lookup: shell variables first, then the environment (unless it was unset).
    // Returns an owned String: env::var gives a new String anyway, so both cases match.
    pub fn get_var(&self, name: &str) -> Option<String> {
        if let Some(value) = self.vars.get(name) {
            return Some(value.clone());
        }
        if self.removed.contains(name) {
            return None; // `unset HOME`: the environment's HOME no longer counts
        }
        env::var(name).ok()
    }

    // NAME=value.
    // A name that came from the environment (PATH, HOME, ...) is already exported in
    // bash, so changing it must reach the children too. After `unset` it is a new,
    // unexported variable.
    pub fn set_var(&mut self, name: &str, value: &str) {
        if env::var_os(name).is_some() && !self.removed.contains(name) {
            self.exported.insert(name.to_string());
        }
        self.vars.insert(name.to_string(), value.to_string()); // Replaces the old value
    }

    // unset NAME: forgets the variable and its export mark. A name from the environment is
    // remembered in `removed`, so lookups skip it and children do not get it either.
    pub fn unset(&mut self, name: &str) {
        self.vars.remove(name);
        self.exported.remove(name);
        if env::var_os(name).is_some() {
            self.removed.insert(name.to_string());
        }
    }

    // Names to take out of a child's environment (Command::env_remove).
    pub fn removed_vars(&self) -> impl Iterator<Item = &String> {
        self.removed.iter()
    }

    // export NAME[=value]: mark the name for children.
    // The value always lives in vars; exported only holds names.
    pub fn export(&mut self, name: &str, value: Option<&str>) {
        if let Some(value) = value {
            self.vars.insert(name.to_string(), value.to_string());
        }
        self.exported.insert(name.to_string()); // A set: exporting twice changes nothing
    }

    // Exported (name, value) pairs, for Command::envs.
    // `export X` without a value and no X anywhere: skipped, like bash.
    pub fn exported_vars(&self) -> Vec<(String, String)> {
        self.exported
            .iter()
            .filter_map(|name| self.get_var(name).map(|value| (name.clone(), value)))
            .collect()
    }

    // The text of an alias, if there is one.
    // Borrows the text from the map, nothing is copied.
    pub fn get_alias(&self, name: &str) -> Option<&str> {
        self.aliases.get(name).map(String::as_str) // Option<&String> -> Option<&str>
    }

    // Defines an alias, or replaces the old text of the same name.
    pub fn set_alias(&mut self, name: &str, value: &str) {
        self.aliases.insert(name.to_string(), value.to_string()); // Replaces the old one
    }

    // Returns false if there was no such alias.
    pub fn remove_alias(&mut self, name: &str) -> bool {
        self.aliases.remove(name).is_some() // remove gives back the old value, if any
    }

    // All aliases sorted by name, for `alias` without arguments.
    // A HashMap has no order, so the pairs are collected and sorted.
    pub fn aliases(&self) -> Vec<(&str, &str)> {
        let mut list: Vec<(&str, &str)> = self
            .aliases
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .collect();
        list.sort(); // Tuples compare by the first item (name) first
        list
    }

    // Alias names only, for the rustyline helper.
    pub fn alias_names(&self) -> Vec<String> {
        self.aliases.keys().cloned().collect()
    }

    // A copy for a builtin inside a pipe or a background job (see exec::run_builtin_isolated).
    // Variables and aliases are copied. Jobs are not, because a Child cannot be copied, so
    // `jobs | cat` lists nothing. `exit` in the copy sets only the copy's exit_code.
    pub fn subshell(&self) -> Shell {
        Shell {
            vars: self.vars.clone(),
            exported: self.exported.clone(),
            removed: self.removed.clone(),
            aliases: self.aliases.clone(),
            last_status: self.last_status,
            exit_code: None,
            jobs: Vec::new(),
            interactive: self.interactive,
            last_background_pid: self.last_background_pid,
        }
    }

    // Stores a background job and returns its number: one more than the newest job, or 1.
    pub fn add_job(&mut self, children: Vec<Child>, command: String) -> usize {
        let id = self.jobs.last().map_or(1, |job| job.id + 1);
        self.jobs.push(Job {
            id,
            children,
            command,
        });
        id
    }
}

// clippy asks for Default when new() takes no arguments (lint new_without_default): then
// code that expects T::default() works too. It just calls new().
impl Default for Shell {
    fn default() -> Self {
        Self::new()
    }
}

// A valid variable name: a letter or _, then letters, digits or _ (same as the grammar).
pub fn is_valid_name(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}
