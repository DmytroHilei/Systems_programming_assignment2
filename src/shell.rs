// SPDX-License-Identifier: MIT

//! State that lives as long as the shell: variables, aliases, last exit status.
//! Exported variables are passed to children with Command::envs instead of
//! std::env::set_var, which is unsafe in edition 2024.

use std::collections::{HashMap, HashSet};

pub struct Shell {
    vars: HashMap<String, String>, // NAME=value, visible only inside the shell
    exported: HashSet<String>,     // Names from `export`, also go to children
    aliases: HashMap<String, String>, // alias name -> replacement text
    pub last_status: i32,          // $?
    pub exit_code: Option<i32>,    // Some(code) once `exit` ran: the REPL stops
}

impl Shell {
    // Empty state, $? = 0.
    pub fn new() -> Self {
        todo!()
    }

    // $NAME lookup: shell variables first, then the environment.
    pub fn get_var(&self, name: &str) -> Option<String> {
        todo!()
    }

    // NAME=value.
    pub fn set_var(&mut self, name: &str, value: &str) {
        todo!()
    }

    // export NAME[=value]: mark the name for children.
    pub fn export(&mut self, name: &str, value: Option<&str>) {
        todo!()
    }

    // Exported (name, value) pairs, for Command::envs.
    pub fn exported_vars(&self) -> Vec<(String, String)> {
        todo!()
    }

    pub fn get_alias(&self, name: &str) -> Option<&str> {
        todo!()
    }

    pub fn set_alias(&mut self, name: &str, value: &str) {
        todo!()
    }

    // Returns false if there was no such alias.
    pub fn remove_alias(&mut self, name: &str) -> bool {
        todo!()
    }

    // All aliases sorted by name, for `alias` without arguments.
    pub fn aliases(&self) -> Vec<(&str, &str)> {
        todo!()
    }
}
