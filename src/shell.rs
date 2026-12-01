// SPDX-License-Identifier: MIT

//! State that lives as long as the shell: variables, aliases, last exit status.
//! Exported variables are passed to children with Command::envs instead of
//! std::env::set_var, which is unsafe in edition 2024.

use std::collections::{HashMap, HashSet};
use std::env;

pub struct Shell {
    vars: HashMap<String, String>, // NAME=value, visible only inside the shell
    exported: HashSet<String>,     // Names from `export`, also go to children
    aliases: HashMap<String, String>, // alias name -> replacement text
    pub last_status: i32,          // $?
    pub exit_code: Option<i32>,    // Some(code) once `exit` ran: the REPL stops
}

impl Shell {
    // Empty state, $? = 0.
    // Struct literal: every field must be given, the compiler checks none is forgotten.
    // The collections allocate nothing until the first insert.
    pub fn new() -> Self {
        Self {
            vars: HashMap::new(),
            exported: HashSet::new(),
            aliases: HashMap::new(),
            last_status: 0,  // Nothing has run yet, so "success"
            exit_code: None, // Keep running until `exit` sets Some(code)
        }
    }

    // $NAME lookup: shell variables first, then the environment.
    // Returns an owned String: env::var gives a new String anyway, so both cases match.
    pub fn get_var(&self, name: &str) -> Option<String> {
        self.vars
            .get(name)
            .cloned() // Option<&String> -> Option<String>
            .or_else(|| env::var(name).ok()) // Only looked up if not a shell variable
    }

    // NAME=value.
    // A name that came from the environment (PATH, HOME, ...) is already exported in
    // bash, so changing it must reach the children too.
    pub fn set_var(&mut self, name: &str, value: &str) {
        if env::var_os(name).is_some() {
            self.exported.insert(name.to_string());
        }
        self.vars.insert(name.to_string(), value.to_string()); // Replaces the old value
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

    // Borrows the text from the map, nothing is copied.
    pub fn get_alias(&self, name: &str) -> Option<&str> {
        self.aliases.get(name).map(String::as_str) // Option<&String> -> Option<&str>
    }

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
}
