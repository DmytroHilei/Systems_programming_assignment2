// SPDX-License-Identifier: MIT

//! The shell as a library: everything except the REPL loop.
//! main.rs only reads lines and calls into these modules, so tests/ can test
//! them directly (same idea as building the tests without main.o in ptop).
//!
//! Flow for one line:
//!   parser::parse -> exec::run_list -> for each pipeline: expand (aliases, $VAR, ~, ., *),
//!   then run it (builtins in the shell, programs as children)

pub mod ast; // Types the parser produces: list, pipeline, command, word, redirect
pub mod builtins; // cd, ls, pwd, exit, alias, unalias, export, jobs, wait
pub mod error; // ShellError and its exit status
pub mod exec; // Runs the AST: chaining, pipes, redirections, background jobs
pub mod expand; // Turns AST words into final strings
pub mod helper; // rustyline helper: completion, highlighting, hints
pub mod parser; // pest grammar -> AST
pub mod shell; // Shell state: variables, aliases, last status, jobs
