# rshell

rshell is a small Unix shell written in Rust for the ITS8020 Systems Programming course (Assignment 2,
"Build a Shell in Rust"). It was written and tested on Linux Ubuntu 24.04.5 with Rust 1.94.

The task has six stages. I'm aiming for stage 5, and the table below shows what works right now.

| Stage | Requirements | Allowed crates | Status |
|---|---|---|---|
| 1 | REPL, builtins `cd`, `ls`, `exit` | none | Done |
| 2 | External commands, expand `~`, `.` and `*` | none | Not started |
| 3 | History, completion, syntax highlighting, stdout and stderr to a file | `rustyline` | Not started |
| 4 | Chaining commands, `alias` | `rustyline` | Not started |
| 5 | Variables, proper parsing | `rustyline`, `pest` | Not started |
| 6 | Background processes | `rustyline`, `pest` | Out of scope |

## Main commands

### Build and test

| Command | What it does |
|---|---|
| `cargo build` | Builds `target/debug/rshell` |
| `cargo run` | Builds and starts the shell |
| `cargo test` | Runs the tests in `tests/` |
| `cargo fmt` | Formats the code (100 columns, see `rustfmt.toml`) |
| `cargo clippy` | Runs the linter |
| `cargo clean` | Removes the build output |

<!-- ![cargo build](docs/screenshots/01-cargo-build.png) -->

### Running the shell

Start it with `cargo run` or `./target/debug/rshell`. The prompt shows the current folder, with the
home folder shortened to `~`:

```
~/Systems_programming_assingment2 $ cd src
~/Systems_programming_assingment2/src $ ls
ast.rs  builtins.rs  error.rs  exec.rs  expand.rs  helper.rs  lib.rs  main.rs  parser.rs  shell.pest  shell.rs
~/Systems_programming_assingment2/src $ cd
~ $ exit
```

The shell runs until `exit` or Ctrl-D (end of input). Each line is split on spaces and tabs, the
first word picks the command and the rest are its arguments. Empty lines are ignored.

## What is handled

### Builtins

Builtins run inside the shell process itself, not as separate programs.

| Command | What it does |
|---|---|
| `cd` | Goes to the home folder (`$HOME`) |
| `cd DIR` | Goes to `DIR` |
| `ls` | Lists the current folder, sorted by name, hidden files left out |
| `ls PATH...` | Lists each path. With more than one, every listing gets a `PATH:` header |
| `ls -a` | Also shows hidden files (names starting with `.`) |
| `ls -l` | One file per line with its type (`d` folder, `l` symlink, `-` file), size in bytes and name |
| `ls -la` | Options can be combined, in one word or separately (`ls -l -a`) |
| `exit` | Quits with the exit code of the last command |
| `exit N` | Quits with code `N` |

`cd` has to be a builtin, because the current folder belongs to each process: a child that changes
its own folder does not move the shell. `ls` is a builtin because the task asks for it. It reads the
folder with `std::fs::read_dir` and does not call `/bin/ls`.

<!-- ![ls, ls -a, ls -la](docs/screenshots/02-ls.png) -->

<!-- ![cd](docs/screenshots/03-cd.png) -->

### Errors

Errors go to stderr with an `rshell:` prefix, and the shell keeps running after them.

| Input | Output |
|---|---|
| `foo` | `rshell: foo: command not found` |
| `cd nope` | `rshell: cd: nope: No such file or directory (os error 2)` |
| `cd a b` | `rshell: cd: too many arguments` |
| `ls nope` | `rshell: ls: nope: No such file or directory (os error 2)` |
| `ls -x` | `rshell: ls: invalid option -- 'x'` |
| `exit abc` | `rshell: exit: abc: numeric argument required` |
| `exit 1 2` | `rshell: exit: too many arguments` |

`ls` with several paths reports a bad one and still lists the others.

<!-- ![errors](docs/screenshots/04-errors.png) -->

### Exit codes

Every command sets an exit status, and the codes are the same as in bash.

| Code | Meaning |
|---|---|
| 0 | Success |
| 1 | Runtime error, such as a folder that does not exist |
| 2 | Wrong use of a builtin, such as `cd a b` |
| 127 | Command not found |

When the shell itself quits, it returns the code given to `exit`, or the last status if it was
`exit` without a number or Ctrl-D. Only the low 8 bits reach the OS, so `exit 256` gives 0, the
same as bash.

<!-- ![exit codes](docs/screenshots/05-exit-codes.png) -->

## Code overview

The code is split into a library (`src/lib.rs` and the modules) and a small `src/main.rs` with the
loop. That way the tests in `tests/` can use the modules directly.

### `src/main.rs`: the loop

- `main`: creates the shell state, then prints the prompt, reads a line and runs it until `exit` or
  Ctrl-D. Returns the exit code.
- `run_line`: splits one line into words and runs the builtin, or reports "command not found".
  Stores the result in `$?`.
- `prompt`: builds the prompt text from the current folder, with `$HOME` shown as `~`.

### `src/shell.rs`: shell state

- `Shell::new`: empty state, with `$?` = 0 and no exit requested.
- `get_var`, `set_var`: read and set shell variables. Lookup falls back to the environment.
- `export`, `exported_vars`: mark variables for child programs and list them.
- `get_alias`, `set_alias`, `remove_alias`, `aliases`: store aliases. `aliases` returns them sorted.

The variable and alias functions are ready, but nothing uses them until stages 4 and 5.

### `src/error.rs`: errors

- `ShellError`: one enum for everything that can go wrong. The variants are `Parse`, `Usage`,
  `CommandNotFound`, `NotExecutable`, `AliasLoop` and `Io`, and an `Io` error carries what the
  shell was doing (`"cd: nope"`).
- `status`: turns an error into its exit code.
- `Display`: turns an error into the message printed on stderr.

### `src/builtins.rs`: builtins

- `is_builtin`: checks a name against the list of builtins.
- `run_builtin`: calls the builtin named by the first word and prints its error, if any.
- `cd`: changes the current folder.
- `ls`: reads the options and lists every path.
- `list_dir`: reads one folder, skips hidden files without `-a` and sorts the names.
- `print_entries`: prints the names on one line, or one per line with `-l`.
- `type_char`: gives the `d`, `l` or `-` letter for `-l`.
- `exit`: checks the argument and asks the loop to stop.

Builtins write to the `out` and `err` they are given, not straight to the terminal, so redirects and
pipes can work with them later.

### `src/exec.rs`: running commands

- `report`: prints an error with the `rshell:` prefix and returns its exit code. It is the only
  place that prints errors.

### Not written yet

`src/ast.rs`, `src/parser.rs`, `src/shell.pest`, `src/expand.rs`, `src/helper.rs` and the rest of
`src/exec.rs` hold only the planned types and function signatures for stages 2 to 5.

## Known limits

- Ctrl-C at the prompt kills the shell. Stage 3 fixes this with `rustyline`.
- Lines are split on whitespace only, so quotes do not work yet (`echo 'a b'`). Stage 5 replaces
  this with a `pest` parser.
- `ls -a` does not show `.` and `..`, because `read_dir` does not return them.
- `ls -l` shows only the type, size and name, without permissions, owner or date.
- `ls` sorts by bytes, so capital letters come first. The real `ls` follows the locale.
- `ls FILE DIR` gives the file a header too. The real `ls` lists files first, without headers.
- `exit abc` prints an error and keeps the shell running. Bash prints the error and exits with 2.
- System error messages end with Rust's `(os error N)`. Removing it would need the `libc` crate,
  which is not on the allowed list.
