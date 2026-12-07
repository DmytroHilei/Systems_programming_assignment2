// SPDX-License-Identifier: MIT

//! The shell as a library: everything except the REPL loop (main.rs). That way tests/
//! can call the modules directly (like building ptop's tests without main.o).
//!
//! One line through the modules:
//!
//!   "ls *.rs | wc -l"
//!     -> parser   text -> AST (ast.rs types)           List { Pipeline [ls *.rs, wc -l] }
//!     -> exec     run_list -> run_pipeline, for each pipeline:
//!          -> expand    aliases, $VAR, ~, ., *        ["ls", "main.rs", "shell.rs"], ["wc", "-l"]
//!          -> run       builtins in the shell (builtins.rs), programs as children
//!     -> $? stored in shell.rs; errors are error.rs ShellError

pub mod ast; // Types the parser produces: list, pipeline, command, word, redirect
pub mod builtins; // cd, ls, pwd, exit, alias, unalias, export, jobs, wait
pub mod error; // ShellError and its exit status
pub mod exec; // Runs the AST: chaining, pipes, redirections, background jobs
pub mod expand; // Turns AST words into final strings
pub mod helper; // rustyline helper: completion, highlighting, hints
pub mod parser; // pest grammar -> AST
pub mod shell; // Shell state: variables, aliases, last status, jobs
