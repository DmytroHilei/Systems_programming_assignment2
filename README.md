# rshell

rshell is a small Unix shell written in Rust for the ITS8020 Systems Programming course (Assignment 2,
"Build a Shell in Rust"). It was written and tested on Linux Ubuntu 24.04.5 with Rust 1.94.

The task has seven stages (deadlines), and all of them are graded by the teacher's automatic tests.
The table below shows what works right now. Besides the crates allowed for each stage, the shell
uses `libc` for one thing only, catching Ctrl-C (see below). The teacher said in a practice that
`libc` is fine for this.

| Stage | Requirements | Allowed crates | Status |
|---|---|---|---|
| 1 | REPL, builtins `cd`, `ls`, `exit` | none | Done |
| 2 | External commands, expand `~`, `.` and `*` | none | Done |
| 3 | History, completion, syntax highlighting, stdout and stderr to a file | `rustyline` | Not started |
| 4 | Chaining commands, `alias`, `pwd` | `rustyline` | Not started |
| 5 | 10 integration tests that run the compiled binary | `rustyline`, any for tests | Not started |
| 6 | Variables, proper parsing | `rustyline`, `pest` | Not started |
| 7 | Background processes | `rustyline`, `pest` | Not started |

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

The shell runs until `exit` or Ctrl-D (end of input). Each line is split on spaces and tabs, and
every word is expanded (`~`, `.`, `*`, see below). The first word picks the command and the rest
are its arguments. Empty lines are ignored.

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

### External commands

A first word that is not a builtin is started as a program, and the shell waits until it finishes.

| Input | What happens |
|---|---|
| `echo hello world` | `echo` is looked up in `$PATH` and gets two arguments |
| `./run.sh` | A name with `/` is run from that path, without a `$PATH` search |
| `sh -c ...` | Any program in `$PATH` works the same way |

The program shares the terminal with the shell: it reads the same input and writes to the same
output. It gets the shell's environment plus the exported shell variables (used from stage 6). Each
argument is passed to the program as it is, because splitting and globbing are the shell's job, not
the OS's.

<!-- ![external commands](docs/screenshots/06-external.png) -->

### Ctrl-C

Ctrl-C stops the running program but not the shell:

```
~ $ sleep 5
^C~ $ echo alive
alive
```

The terminal sends SIGINT to the shell and to the program it is waiting for. The shell catches
SIGINT with an empty handler, so the signal no longer kills it. Ignoring the signal (`SIG_IGN`)
would not work here, because ignored signals stay ignored in every program the shell starts, and
`sleep 5` could not be stopped. A handler is reset to the default when a new program starts, so the
program still dies from Ctrl-C. A program killed this way gives `$?` = 130 (128 + 2).

Ctrl-C at the prompt throws away the typed line. The prompt is not printed again yet, which comes
with `rustyline` in stage 3.

<!-- ![Ctrl-C](docs/screenshots/08-ctrl-c.png) -->

### Expansion

Every word goes through these steps before the command runs, in this order.

| Word | Becomes | Rule |
|---|---|---|
| `~` | `/home/user` | `~` alone or at the start of `~/...` is replaced with `$HOME` |
| `~/x` | `/home/user/x` | |
| `.` | `/current/folder` | `.` alone or at the start of `./...` is replaced with the current folder |
| `./c.txt` | `/current/folder/c.txt` | `.hidden` and `..` are left as they are |
| `*.rs` | `a.rs b.rs` | `*` matches any number of characters, `?` exactly one |
| `src/*.rs` | `src/lib.rs src/main.rs` | The wildcard can follow a folder |
| `.*.rs` | `.hid.rs` | Hidden files match only if the pattern starts with `.` |
| `*.zzz` | `*.zzz` | No match: the word stays as it is, like in bash |

Matches are sorted by name. A folder that does not exist counts as no match, but a folder that
cannot be read gives an error instead of silently matching nothing:
`rshell: locked/*: Permission denied (os error 13)`.

<!-- ![expansion](docs/screenshots/07-expansion.png) -->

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
| `./noexec.sh` | `rshell: /folder/noexec.sh: permission denied` |
| `echo locked/*` | `rshell: locked/*: Permission denied (os error 13)` |

`ls` with several paths reports a bad one and still lists the others.

<!-- ![errors](docs/screenshots/04-errors.png) -->

### Exit codes

Every command sets an exit status, and the codes are the same as in bash.

| Code | Meaning |
|---|---|
| 0 | Success |
| 1 | Runtime error, such as a folder that does not exist |
| 2 | Wrong use of a builtin, such as `cd a b` |
| 126 | The file exists but cannot be run (no execute permission, or a folder) |
| 127 | Command not found |
| 128 + N | The program was killed by signal N, such as 143 for SIGTERM (15) |

A program that exits normally passes its own code on, so `false` gives 1.

When the shell itself quits, it returns the code given to `exit`, or the last status if it was
`exit` without a number or Ctrl-D. Only the low 8 bits reach the OS, so `exit 256` gives 0, the
same as bash.

<!-- ![exit codes](docs/screenshots/05-exit-codes.png) -->

## Code overview

The code is split into a library (`src/lib.rs` and the modules) and a small `src/main.rs` with the
loop. That way the tests in `tests/` can use the modules directly.

### `src/main.rs`: the loop

- `main`: installs the Ctrl-C handler, creates the shell state, then prints the prompt, reads a line
  and runs it until `exit` or Ctrl-D. Returns the exit code.
- `on_sigint`: the empty SIGINT handler.
- `install_sigint_handler`: registers it with `sigaction`. `SA_RESTART` makes a read or wait that
  Ctrl-C interrupted continue instead of failing.
- `run_line`: splits one line into words, runs them and stores the result in `$?`. Prints the
  error if there is one.
- `run_words`: expands every word and runs the command. This is the stage 2 path, and the parser
  replaces it in stage 6.
- `prompt`: builds the prompt text from the current folder, with `$HOME` shown as `~`.

### `src/shell.rs`: shell state

- `Shell::new`: empty state, with `$?` = 0 and no exit requested.
- `get_var`, `set_var`: read and set shell variables. Lookup falls back to the environment.
- `export`, `exported_vars`: mark variables for child programs and list them.
- `get_alias`, `set_alias`, `remove_alias`, `aliases`: store aliases. `aliases` returns them sorted.

The variable and alias functions are ready, but nothing uses them until stages 4 and 6.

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

### `src/expand.rs`: expansion

- `expand_plain`: expands one word: `~`, then `.`, then the glob if the word has `*` or `?`.
- `expand_tilde`: replaces `~` at the start with `$HOME`.
- `expand_dot`: replaces `.` at the start with the current folder.
- `glob`: lists the folder, keeps the matching names and sorts them. No match gives the pattern
  back.
- `matches`: checks one name against a pattern.
- `match_from`: the recursive part of `matches`. `*` tries every possible length until the rest of
  the pattern fits.

### `src/exec.rs`: running commands

- `run_single`: runs one command, as a builtin if it is one, otherwise as a program.
- `run_external`: starts a program and waits for it.
- `spawn`: builds the `std::process::Command` with the arguments, environment and input/output.
- `spawn_error`: turns a failed start into "command not found" (127) or "permission denied" (126).
- `status_code`: turns the program's exit status into the number for `$?`.
- `report`: prints an error with the `rshell:` prefix and returns its exit code. It is the only
  place that prints errors.

### Not written yet

`src/ast.rs`, `src/parser.rs`, `src/shell.pest`, `src/helper.rs`, the rest of `src/exec.rs` and
`src/expand.rs` hold only the planned types and function signatures for stages 3 to 7.

## Known limits

- Ctrl-C at the prompt does not print a new prompt (the old one stays on the `^C` line).
- Lines are split on whitespace only, so quotes do not work yet (`sh -c "exit 7"` breaks). Stage 6
  replaces this with a `pest` parser.
- Wildcards work only in the last part of a path: `src/*.rs` works, `*/main.rs` does not.
- `~user` (another user's home folder) is not expanded.
- File names that are not valid UTF-8 are skipped by the glob, because arguments are stored as
  `String`.
- `ls -a` does not show `.` and `..`, because `read_dir` does not return them.
- `ls -l` shows only the type, size and name, without permissions, owner or date.
- `ls` sorts by bytes, so capital letters come first. The real `ls` follows the locale.
- `ls FILE DIR` gives the file a header too. The real `ls` lists files first, without headers.
- `exit abc` prints an error and keeps the shell running. Bash prints the error and exits with 2.
- System error messages end with Rust's `(os error N)`. `libc::strerror` could remove it, but I
  use `libc` only for Ctrl-C.
