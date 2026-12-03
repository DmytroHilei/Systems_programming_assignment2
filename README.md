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
| 6 | Variables, proper parsing | `rustyline`, `pest` | Parser done, variables partly |
| 7 | Background processes | `rustyline`, `pest` | Not started |

## Main commands

### Build and test

| Command | What it does |
|---|---|
| `cargo build` | Builds `target/debug/rshell` |
| `cargo run` | Builds and starts the shell |
| `cargo test` | Runs the parser tests in `tests/parser_tests.rs` |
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

The shell runs until `exit` or Ctrl-D (end of input). Each line is parsed with a `pest` grammar
(see Parsing below), then every word is expanded (`~`, `.`, `*`, `$VAR`). The first word picks the
command and the rest are its arguments. Empty lines are ignored.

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

### Parsing

A line is read by a grammar (`src/shell.pest`) instead of being cut at spaces. The grammar turns
the text into a tree (`src/ast.rs`): a list of pipelines joined by `;`, `&&`, `||`, each pipeline
a list of commands joined by `|`, each command a list of words and redirects.

| Input | What happens |
|---|---|
| `echo 'a   b'` | Single quotes keep everything as it is, spaces and `$` included: one argument `a   b` |
| `echo "hi $USER"` | Double quotes keep spaces but replace `$VAR`: one argument `hi dmytro` |
| `echo a"b"'c'` | Parts with no space between them are one argument: `abc` |
| `echo ""` | An empty argument (bash does the same) |
| `a ; b` | Runs `a`, then `b` |
| `a && b` | Runs `b` only if `a` succeeded (`$?` = 0) |
| `a \|\| b` | Runs `b` only if `a` failed (`$?` not 0) |
| `false && x \|\| echo y` | `x` is skipped and keeps the 1 from `false`, so `echo y` runs |
| `exit 3; echo x` | `exit` also stops the rest of the line |

`$?` is updated after every command, so `false; echo $?` prints 1. Words are expanded just before
their command runs, so in `cd src; echo *.rs` the `*` sees the files in `src`.

The grammar also reads pipes (`|`), redirects (`>`, `>>`, `2>`, `2>>`, `&>`) and assignments
(`X=1 cmd`), but running pipes and redirects comes in stages 3 and 4. Until then the shell says so
instead of running the command with its output in the wrong place.

How the grammar works:

- Rules are tried in order and the first one that fits wins (PEG). So `"||"` is tried before `"|"`,
  and `"2>"` before a word, otherwise `2> err.txt` would be the argument `2`.
- `X=1` is an assignment only with no spaces around `=`. `X = 1` is three words, like in bash.
- A `$` with no name after it (`echo $`, `5$`) stays as text.

<!-- ![parsing](docs/screenshots/09-parsing.png) -->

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

Every word goes through these steps before the command runs, in this order. `~`, `.` and `*` work
only in words with no quotes or `$` in them.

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
| `$HOME`, `${HOME}` | `/home/user` | The variable's value. Unset gives nothing |
| `$?` | `0` | Exit status of the last command |
| `"*.rs"`, `'~'` | `*.rs`, `~` | Quoted text is never expanded |
| `$NOPE` / `"$NOPE"` | no argument / one empty argument | Like bash |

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
| `echo 'abc` | `rshell: syntax error: missing closing '` |
| `ls \|` | `rshell: syntax error: unexpected end of line` |
| `a ; ; b` | `rshell: syntax error: unexpected ';'` |
| `echo > *.rs` | `rshell: ambiguous redirect` (the name matches more than one file) |

`ls` with several paths reports a bad one and still lists the others.

<!-- ![errors](docs/screenshots/04-errors.png) -->

### Exit codes

Every command sets an exit status, and the codes are the same as in bash.

| Code | Meaning |
|---|---|
| 0 | Success |
| 1 | Runtime error, such as a folder that does not exist |
| 2 | Wrong use of a builtin, such as `cd a b`, or a syntax error |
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
- `run_line`: parses one line and runs it. A syntax error is printed and sets `$?` to 2.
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

### `src/shell.pest` and `src/parser.rs`: parsing

- `shell.pest`: the grammar, one rule per piece of the tree (`list`, `pipeline`, `command`,
  `assignment`, `redirect`, `word` and the parts of a word).
- `parse`: runs the grammar on a line and builds the tree. Gives nothing for a blank line.
- `syntax_error`: turns pest's error into a short message with the character where parsing stopped.
- `unclosed_quote`: finds a quote that was opened but not closed, for a clearer message.
- `build_list`, `build_chain_op`, `build_pipeline`, `build_command`, `build_assignment`,
  `build_word`, `build_variable`, `build_redirect`, `build_redirect_kind`: one function per grammar
  rule. Each takes what pest matched and returns the `ast.rs` type. `build_word` also cuts off the
  quotes.

The parser only builds the tree: nothing is expanded or run there.

### `src/expand.rs`: expansion

- `expand_command`: expands all words, assignment values and redirect targets of one command.
- `expand_word`: a word with only unquoted text goes to `expand_plain`. Any other word is glued
  together from its parts, with no globbing.
- `expand_parts`: glues the parts of a word, putting in the values of `$VAR`s.
- `lookup_var`: the value of one variable, or `$?`.

- `expand_plain`: expands one word: `~`, then `.`, then the glob if the word has `*` or `?`.
- `expand_tilde`: replaces `~` at the start with `$HOME`.
- `expand_dot`: replaces `.` at the start with the current folder.
- `glob`: lists the folder, keeps the matching names and sorts them. No match gives the pattern
  back.
- `matches`: checks one name against a pattern.
- `match_from`: the recursive part of `matches`. `*` tries every possible length until the rest of
  the pattern fits.

### `src/exec.rs`: running commands

- `run_list`: runs the pipelines of a line, using `$?` to decide on `&&` and `||`.
- `run_pipeline`: expands and runs one pipeline. Only a single command for now.
- `run_single`: runs one command, as a builtin if it is one, otherwise as a program.
- `run_external`: starts a program and waits for it.
- `spawn`: builds the `std::process::Command` with the arguments, environment and input/output.
- `spawn_error`: turns a failed start into "command not found" (127) or "permission denied" (126).
- `status_code`: turns the program's exit status into the number for `$?`.
- `report`: prints an error with the `rshell:` prefix and returns its exit code. It is the only
  place that prints errors.

### Not written yet

`src/helper.rs`, aliases in `src/expand.rs`, pipes and redirects in `src/exec.rs`, and `alias`,
`unalias` and `export` in `src/builtins.rs` hold only the planned function signatures.

## Known limits

- Ctrl-C at the prompt does not print a new prompt (the old one stays on the `^C` line).
- Pipes and redirects are parsed but not run yet (stages 3 and 4).
- `X=1` on its own does nothing yet: saving shell variables comes in stage 6. `X=1 cmd` already
  passes `X` to `cmd`.
- No backslash escapes (`echo a\ b`) and no `<` input redirect.
- `~`, `.` and `*` are not expanded in words that also have quotes or `$`: `~/"my dir"` stays as it
  is.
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
