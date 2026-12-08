// SPDX-License-Identifier: MIT

//! State that lives as long as the shell: variables, aliases, $?, background jobs.
//!
//!   Shell
//!    |- vars        NAME -> value          X=1
//!    |- exported    names for children     export X
//!    |- removed     unset env names        unset HOME
//!    |- aliases     name -> text           alias ll='ls -l'
//!    |- capture     inside $(...): the pipe that stdout goes into
//!    `- last_status ($?), exit_code, jobs, interactive, last_background_pid ($!)
//!
//! The shell never changes its own environment (std::env::set_var is unsafe in edition
//! 2024): exported variables are given to each child with Command::envs in exec::spawn.

// HashMap  key -> value, O(1) lookup, no order        vars, aliases
// HashSet  keys only, "is it in?" in O(1), no dups     exported, removed
// No order in either: that is why `alias` and `export` sort before printing.
use std::collections::{HashMap, HashSet};
use std::env;
use std::io::PipeWriter;
use std::process::Child;

// A background pipeline started with `&`. `a | b &` keeps both processes: each must be
// waited for, or it stays a zombie. A Child cannot be cloned, so neither can Job or Shell.
pub struct Job {
    pub id: usize,            // The [1] in "[1] 12345"
    pub children: Vec<Child>, // Every process of the pipeline (waited for by reap_jobs or `wait`)
    pub command: String,      // Text for "[1] Done  sleep 5"
}

// Everything the shell remembers between lines. Made once in main and passed down as
// &mut Shell (no global state). Private fields change only through the methods below.
pub struct Shell {
    vars: HashMap<String, String>, // NAME=value, visible only inside the shell
    exported: HashSet<String>,     // Names from `export`, also go to children
    // `unset` names that are still in the shell's own environment: hidden from lookups
    // and from children
    removed: HashSet<String>,
    aliases: HashMap<String, String>, // alias name -> replacement text
    pub last_status: i32,             // $?
    pub exit_code: Option<i32>,       // Some(code) once `exit` ran: the REPL stops
    pub jobs: Vec<Job>,               // Background jobs still running (or not yet reaped)
    pub interactive: bool,            // A person at a terminal: print job messages
    pub last_background_pid: Option<u32>, // $!: process ID of the newest background job
    // None = output goes to the terminal. Some(pipe) inside $(...): commands write into the
    // pipe instead, and expand::run_command_sub reads it (see exec::default_stdout)
    pub capture: Option<PipeWriter>,
}

impl Shell {
    // Empty state, $? = 0. A struct literal: the compiler checks no field is forgotten.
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
            capture: None,             // Output to the terminal
        }
    }

    // $NAME lookup, in this order:
    //   1. vars          X=1 set in the shell: wins
    //   2. removed       after `unset HOME`: not there, even if the environment has it
    //   3. environment   HOME, PATH, ... as the shell got them at start
    //
    //   X=1; echo $X -> 1      echo $HOME -> /home/user      unset HOME; echo $HOME -> (empty)
    // get/contains take a &str although the keys are String (String: Borrow<str>).
    // env::var(..).ok(): Result -> Option (not set, or not UTF-8 -> None).
    pub fn get_var(&self, name: &str) -> Option<String> {
        if let Some(value) = self.vars.get(name) {
            return Some(value.clone()); // An owned copy: the map keeps its own
        }
        if self.removed.contains(name) {
            return None;
        }
        env::var(name).ok()
    }

    // NAME=value. A name from the environment is already exported (like bash), so it is
    // marked again: `PATH=/my/bin` must reach the children. After `unset` it is a new,
    // unexported variable, hence the `removed` check.
    //   X=1          vars X=1                       children do not see it
    //   PATH=/bin    vars PATH=/bin, PATH exported  children get the new PATH
    // var_os, not var: only "is it there?" matters, and var fails on non-UTF-8 values.
    pub fn set_var(&mut self, name: &str, value: &str) {
        if env::var_os(name).is_some() && !self.removed.contains(name) {
            self.exported.insert(name.to_string());
        }
        self.vars.insert(name.to_string(), value.to_string()); // Replaces the old value
    }

    // unset NAME: forgets the value and the export mark.
    // A name from the environment cannot be taken out of it (remove_var is unsafe), so it
    // goes into `removed` instead, which two places check:
    //   get_var   $HOME is empty
    //   spawn     env_remove: children do not get HOME either
    pub fn unset(&mut self, name: &str) {
        self.vars.remove(name);
        self.exported.remove(name);
        if env::var_os(name).is_some() {
            self.removed.insert(name.to_string());
        }
    }

    // Names for env_remove in exec::spawn, without making the field pub.
    // impl Iterator<Item = &String>: "some iterator of &String", borrowed from self.
    pub fn removed_vars(&self) -> impl Iterator<Item = &String> {
        self.removed.iter()
    }

    // export NAME[=value]: marks the name for children. The value lives only in vars (or
    // the environment) and is read when a child starts.
    //   export X=1    vars X=1, mark X
    //   export X      only mark X:  export X; X=2  -> children get 2
    pub fn export(&mut self, name: &str, value: Option<&str>) {
        if let Some(value) = value {
            self.vars.insert(name.to_string(), value.to_string());
        }
        // Already marked: insert returns false (ignored), so no duplicates
        self.exported.insert(name.to_string());
    }

    // (name, value) of every exported name, for Command::envs in exec::spawn.
    //   export X=1 -> [("X", "1")]      export Y (no Y anywhere) -> skipped, like bash
    // filter_map keeps only the Some results.
    pub fn exported_vars(&self) -> Vec<(String, String)> {
        self.exported
            .iter()
            .filter_map(|name| self.get_var(name).map(|value| (name.clone(), value)))
            .collect()
    }

    // The text of an alias (for expand_aliases), borrowed from the map, not copied.
    // map(String::as_str) = map(|text| text.as_str()): Option<&String> -> Option<&str>.
    pub fn get_alias(&self, name: &str) -> Option<&str> {
        self.aliases.get(name).map(String::as_str)
    }

    // alias name=value. insert replaces the old text of the same name.
    pub fn set_alias(&mut self, name: &str, value: &str) {
        self.aliases.insert(name.to_string(), value.to_string());
    }

    // unalias name. remove gives back Some(old text) if it existed; is_some() -> the bool
    // for "unalias: x: not found".
    pub fn remove_alias(&mut self, name: &str) -> bool {
        self.aliases.remove(name).is_some()
    }

    // All aliases sorted by name, for `alias` without arguments.
    //   [("la", "ls -a"), ("ll", "ls -l")]
    // A HashMap has no order, so the pairs are collected into a Vec and sorted there.
    pub fn aliases(&self) -> Vec<(&str, &str)> {
        let mut list: Vec<(&str, &str)> = self
            .aliases
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .collect();
        list.sort(); // Tuples compare by the first item (name) first
        list
    }

    // Alias names only, for the rustyline helper (colours and Tab).
    // cloned(): owned Strings, because the helper keeps them after this borrow ends.
    pub fn alias_names(&self) -> Vec<String> {
        self.aliases.keys().cloned().collect()
    }

    // A copy for a builtin in a pipe or background job (exec::run_builtin_isolated). Bash
    // runs those in a subshell, so they cannot change the shell:
    //   cd /tmp | cat     exit 3 | cat     export Q=1 | cat     -> the shell is unchanged
    //
    //   collections   .clone()   same variables and aliases
    //   exit_code     None       `exit` stops only the copy
    //   jobs          empty      a Child cannot be copied (`jobs | cat` lists nothing)
    //   capture       try_clone  inside $(...) the copy writes into the same pipe
    // Not #[derive(Clone)]: Job is not Clone, and exit_code and jobs must differ anyway.
    // The current folder is not in Shell: run_builtin_isolated saves and restores it.
    pub fn subshell(&self) -> Shell {
        Shell {
            vars: self.vars.clone(),
            exported: self.exported.clone(),
            removed: self.removed.clone(),
            aliases: self.aliases.clone(),
            last_status: self.last_status, // Copy types: plain assignment, no clone
            exit_code: None,
            jobs: Vec::new(),
            interactive: self.interactive,
            last_background_pid: self.last_background_pid,
            // A pipe end is an open file: try_clone gives a second handle to the same pipe.
            // ok(): if that fails (no free file descriptors), output goes to the terminal
            capture: self.capture.as_ref().and_then(|pipe| pipe.try_clone().ok()),
        }
    }

    // Stores a background job and returns its number (the [1] in "[1] 12345").
    //   no jobs -> 1      jobs [1, 2] -> 3      all reaped -> 1 again
    // last().map_or(1, f): None -> 1, Some(job) -> job.id + 1 (the last has the biggest id).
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

// clippy (new_without_default): new() takes no arguments, so Default should exist too.
impl Default for Shell {
    fn default() -> Self {
        Self::new()
    }
}

// A valid variable name: a letter or _, then letters, digits or _ (like `name` in
// shell.pest). Used by export, unset and the highlighter.
//   X, _a, PATH2 -> true      1X, a-b, "" -> false
pub fn is_valid_name(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}
