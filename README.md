# rshell

rshell is a small Unix shell written in Rust for the ITS8020 Systems Programming course (Assignment 2,
"Build a Shell in Rust"). It was written and tested on Linux Ubuntu 24.04.5 with Rust 1.94.

The task has seven stages (deadlines), and all of them are graded by the teacher's automatic tests.
The table below shows what works right now. Besides the crates allowed for each stage, the shell
uses `libc` for one thing only, catching Ctrl-C (see below). The teacher said in a practice session
that `libc` is fine for this.

| Stage | Requirements | Allowed crates | Status |
|---|---|---|---|
| 1 | REPL, builtins `cd`, `ls`, `exit` | none | Done |
| 2 | External commands, expand `~`, `.` and `*` | none | Done |
| 3 | History, completion, syntax highlighting, stdout and stderr to a file | `rustyline` | Done |
| 4 | Chaining commands, `alias`, `pwd` | `rustyline` | Done |
| 5 | 10 integration tests that run the compiled binary | `rustyline`, any for tests | Done |
| 6 | Variables, proper parsing | `rustyline`, `pest` | Done |
| 7 | Background processes | `rustyline`, `pest` | Done |

## Quick demo

Start the shell from the repository folder (`cargo build --release && ./target/release/rshell`)
and type each line. Several commands joined with `;` can be pasted as one line.

| Stage | Type this | You should see |
|---|---|---|
| 1 | `pwd` | The repository folder |
| 1 | `cd src; pwd` | `.../src`, and the prompt changes too |
| 1 | `cd; pwd` | The home folder, prompt `~ $ ` |
| 1 | `cd /no; echo $?` | `rshell: cd: /no: No such file or directory (os error 2)`, then `1` |
| 1 | `ls`, `ls -a`, `ls -l src` | Names on one line; plus hidden files; type, size and name per line |
| 1 | `ls src Cargo.toml` | `Cargo.toml` first, then `src:` and its files |
| 1 | `ls \| cat` | One name per line (output is not a terminal) |
| 2 | `echo ~ ~/x` | The home folder, and `x` inside it |
| 2 | `echo . ./src` | Absolute paths of the current folder and `src` |
| 2 | `echo src/*.rs` | The `.rs` files in `src`, sorted |
| 2 | `echo *.zzz` | `*.zzz`: no match, the word stays |
| 2 | `echo "src/*.rs" 'src/*.rs'` | `src/*.rs src/*.rs`: quotes stop expansion |
| 2 | `nosuchcmd; echo $?` | `rshell: nosuchcmd: command not found`, then `127` |
| 2 | `./README.md; echo $?` | `permission denied`, then `126` |
| 2 | `sleep 10`, Ctrl-C, then `echo $?` | The prompt comes back, then `130` |
| 3 | `gr` + Tab, then `cat sr` + Tab | Command names (`grep`, `groups`, ...), then `cat src/` |
| 3 | Type `ls`, `nope`, `"x"`, `\|` | Green, red, yellow, cyan |
| 3 | Up arrow; start typing an earlier line | History; a grey hint, Right arrow accepts it |
| 3 | Ctrl-C on a half-typed line; then Ctrl-D | A new prompt; the shell exits and saves the history |
| 3 | `echo one > /tmp/o.txt; echo two >> /tmp/o.txt; cat /tmp/o.txt` | `one`, `two` |
| 3 | `ls nope 2> /tmp/e.txt; cat /tmp/e.txt` | The error appears only through `cat` |
| 3 | `ls nope src &> /tmp/b.txt; cat /tmp/b.txt` | The error and the listing, both in one file |
| 4 | `false && echo A \|\| echo B; echo C` | `B`, `C` |
| 4 | `ls src \| wc -l` | The number of files in `src` |
| 4 | `cat src/main.rs \| grep fn \| wc -l` | A number: three programs in one pipe |
| 4 | `cd / \| cat; pwd` | The folder has not changed |
| 4 | `exit 3 \| cat; echo alive` | `alive`: the shell keeps running |
| 4 | `alias ll='ls -l'; ll src` | Long listing of `src` |
| 4 | `alias l='ll -a'; l tests` | Chain `l` -> `ll` -> `ls -l -a` |
| 4 | `alias ls='ls -a'; ls; unalias ls` | No endless loop, hidden files shown |
| 5 | `./tests/run.sh` (in bash) | `10 tests, all passed` |
| 6 | `echo 'single $HOME' "double $HOME"` | `single $HOME double /home/...` |
| 6 | `echo a"b"'c'$HOME` | `abc/home/...`: one argument from four parts |
| 6 | `ls \|`, then `echo 'abc` | `syntax error: unexpected end of line`, `syntax error: missing closing '` |
| 6 | `X=hello; sh -c 'echo child: $X'` | `child:`: not exported |
| 6 | `export X; sh -c 'echo child: $X'` | `child: hello` |
| 6 | `Y=only sh -c 'echo $Y'; echo [$Y]` | `only`, then `[]`: only for that command |
| 6 | `printf [%s] "$NOPE" x; echo` | `[][x]`: the quoted empty variable stays one argument |
| 6 | `N=$(ls src \| wc -l); echo "$N files"` | The number of files in `src`: the output of a command became a variable |
| 6 | `X="a b"; printf [%s] $X "$X"; echo` | `[a][b][a b]`: without quotes the value is split at the space |
| 7 | `sleep 5 &`, then `jobs` | `[1] 12345`, `[1] Running  sleep 5` |
| 7 | Wait 5 seconds, press Enter | `[1] Done  sleep 5` |
| 7 | `sleep 100 &`, `kill $!`, press Enter | `[1] Exit 143  sleep 100` (128 + SIGTERM 15) |
| 7 | `sleep 100 &`, Ctrl-C at the prompt, `jobs` | The job still runs (own process group); then `kill $!` |
| 7 | `sleep 2 & sleep 1 &`, then `wait` | Waits about 2 seconds |
| - | `./target/release/rshell -c 'echo hi; exit 3'; echo $?` (in bash) | `hi`, then `3` |

## Main commands

### Build and test

| Command | What it does |
|---|---|
| `cargo build` | Builds `target/debug/rshell` |
| `cargo build --release` | Builds the optimised `target/release/rshell` |
| `cargo run` | Builds and starts the shell |
| `./tests/run.sh` | Runs the integration tests against `target/release/rshell` |
| `SHELL_BIN=path ./tests/run.sh` | Runs the integration tests against another shell binary |
| `nu tests/tests.nu $PWD/target/release/rshell` | Runs the teacher's grading tests (needs [nushell](https://www.nushell.sh)) |
| `cargo test` | Runs the parser and highlighter tests written in Rust |
| `cargo fmt` | Formats the code (100 columns, see `rustfmt.toml`) |
| `cargo clippy` | Runs the linter |
| `cargo clean` | Removes the build output |

<!-- ![cargo build](docs/screenshots/01-cargo-build.png) -->

### Running the shell

| Command | What it does |
|---|---|
| `rshell` | Starts the interactive shell |
| `rshell -c 'ls \| wc -l'` | Runs one line and exits with its status |
| `rshell script.sh` | Runs a file line by line |
| `printf 'ls\n' \| rshell` | Reads the lines from a pipe, with no prompt (this is how the tests run it) |

The prompt shows the current folder, with the home folder shortened to `~`:

```
~/Systems_programming_assingment2 $ cd src
~/Systems_programming_assingment2/src $ ls
ast.rs  builtins.rs  error.rs  exec.rs  expand.rs  helper.rs  lib.rs  main.rs  parser.rs  shell.pest  shell.rs
~/Systems_programming_assingment2/src $ cd
~ $ exit
```

The shell runs until `exit` or Ctrl-D (end of input). Each line is parsed with a `pest` grammar,
then each pipeline is expanded (aliases, `$VAR`, `~`, `.`, `*`) and run in turn. Empty lines are
ignored. With `-c` or a script, each line of the text is run the same way.

## What is handled

### Builtins

Builtins run inside the shell process itself, not as separate programs.

| Command | What it does |
|---|---|
| `cd` | Goes to the home folder (`$HOME`) |
| `cd DIR` | Goes to `DIR` |
| `pwd` | Prints the current folder |
| `ls` | Lists the current folder, sorted by name, hidden files left out |
| `ls PATH...` | Lists the paths in name order: files first as plain names, then each folder with a `FOLDER:` header, like the real `ls` |
| `ls -a` | Also shows hidden files (names starting with `.`) |
| `ls -l` | One file per line with its type (`d` folder, `l` symlink, `-` file), size in bytes and name |
| `ls -la` | Options can be combined, in one word or separately (`ls -l -a`) |
| `alias` | Lists all aliases |
| `alias NAME='TEXT'` | Defines an alias |
| `alias NAME` | Shows one alias |
| `unalias NAME...` | Removes aliases |
| `export` | Lists the exported variables |
| `export NAME=VALUE` | Sets a variable and passes it to programs started later |
| `export NAME` | Passes an existing variable to programs started later |
| `unset NAME...` | Removes variables, also ones that came from the environment |
| `jobs` | Lists the background jobs that are still running |
| `wait` | Waits until every background job has finished |
| `exit` | Quits with the exit code of the last command |
| `exit N` | Quits with code `N` |

`cd`, `export`, `unset`, `alias` and `unalias` have to be builtins, because they change the shell
itself. A child process that changes its own folder or variables does not change the shell. `ls`
and `pwd` are builtins because the task asks for it. `ls` reads the folder with `std::fs::read_dir`
and does not call `/bin/ls`.

`ls` prints the names on one line when it writes to the terminal, and one name per line when it
writes to a pipe or a file. The real `ls` does the same, so `ls | wc -l` counts files.

<!-- ![ls, ls -a, ls -la](docs/screenshots/02-ls.png) -->

<!-- ![cd and pwd](docs/screenshots/03-cd.png) -->

### External commands

A first word that is not a builtin is started as a program, and the shell waits until it finishes.

| Input | What happens |
|---|---|
| `echo hello world` | `echo` is looked up in `$PATH` and gets two arguments |
| `./run.sh` | A name with `/` is run from that path, without a `$PATH` search |
| `sh -c 'exit 7'` | Any program in `$PATH` works the same way |

The program shares the terminal with the shell: it reads the same input and writes to the same
output. It gets the shell's environment plus the exported shell variables. Each argument is passed to
the program as it is, because splitting and globbing are the shell's job, not the OS's.

<!-- ![external commands](docs/screenshots/06-external.png) -->

### Line editing (stage 3)

The interactive shell uses the `rustyline` crate for reading lines.

| Key or feature | What it does |
|---|---|
| Up / Down | Goes through earlier lines (history) |
| Tab on a command name | Completes builtins, aliases and programs in `$PATH`. A command name is the first word, or a word after `\|`, `;`, `&&`, `\|\|` or `&` |
| Tab on other words | Completes a file name |
| Tab twice | Lists all choices when there is more than one |
| Grey text after the cursor | The rest of the newest history line that starts with what is typed. Right arrow accepts it |
| Colours while typing | Known command green, unknown command red, quoted text yellow, operators cyan |

The history is saved in `$XDG_STATE_HOME/rshell/history`, which is
`~/.local/state/rshell/history` when `XDG_STATE_HOME` is not set (the XDG base directory rules). It
is saved when the shell exits and loaded when it starts. When the input comes from a pipe instead of
a person, the shell saves no history and prints no prompt.

<!-- ![colours and completion](docs/screenshots/10-rustyline.png) -->

### Ctrl-C

Ctrl-C stops the running program but not the shell:

```
~ $ sleep 5
^C
~ $ echo $?
130
```

The terminal sends SIGINT to the shell and to the program it is waiting for. The shell catches
SIGINT with an empty handler, so the signal no longer kills it. Ignoring the signal (`SIG_IGN`)
would not work here, because ignored signals stay ignored in every program the shell starts, and
`sleep 5` could not be stopped. A handler is reset to the default when a new program starts, so the
program still dies from Ctrl-C. A program killed this way gives `$?` = 130 (128 + 2).

Ctrl-C at the prompt throws away the typed line and shows a new prompt. Background jobs are not
affected by Ctrl-C (see Background jobs).

<!-- ![Ctrl-C](docs/screenshots/08-ctrl-c.png) -->

### Parsing (stage 6)

A line is read by a grammar (`src/shell.pest`) instead of being cut at spaces. The grammar turns
the text into a tree (`src/ast.rs`): a list of pipelines joined by `;`, `&&`, `||` or `&`, each
pipeline a list of commands joined by `|`, each command a list of words and redirects.

| Input | What happens |
|---|---|
| `echo 'a   b'` | Single quotes keep everything as it is, spaces and `$` included: one argument `a   b` |
| `echo "hi $USER"` | Double quotes keep spaces but replace `$VAR`: one argument `hi dmytro` |
| `echo a"b"'c'` | Parts with no space between them are one argument: `abc` |
| `echo ""` | An empty argument (bash does the same) |

How the grammar works:

- Rules are tried in order and the first one that fits wins (PEG). So `"||"` is tried before `"|"`,
  `"&&"` before `"&"`, and `"2>"` before a word, otherwise `2> err.txt` would be the argument `2`.
- `X=1` is an assignment only with no spaces around `=`. `X = 1` is three words, like in bash.
- A `$` with no name after it (`echo $`, `5$`) stays as text.

<!-- ![parsing](docs/screenshots/09-parsing.png) -->

### Chaining and pipes (stage 4)

| Input | What happens |
|---|---|
| `a ; b` | Runs `a`, then `b` |
| `a && b` | Runs `b` only if `a` succeeded (`$?` = 0) |
| `a \|\| b` | Runs `b` only if `a` failed (`$?` not 0) |
| `false && x \|\| echo y` | `x` is skipped, so `$?` is still 1 from `false`, and `echo y` runs |
| `exit 3; echo x` | `exit` also stops the rest of the line |
| `ls \| grep rs` | The output of `ls` becomes the input of `grep` |
| `cat f \| sort \| head -3` | Any number of commands; all of them run at the same time |

`$?` is updated after every command, so `false; echo $?` prints 1. Words are expanded just before
their command runs, so in `cd src; echo *.rs` the `*` sees the files in `src`.

In a pipe, the output of one program goes straight into the next one through an OS pipe, without
passing through the shell. A builtin in a pipe (`ls | grep x`) writes its output into memory first,
and a separate thread feeds it into the pipe. The status of a pipeline is the status of its last
command, like in bash: `false | true` gives 0.

A builtin in a pipe or in the background cannot change the shell, the same as in bash:
`cd / | cat`, `export X=1 | cat`, `exit 3 | cat` and `cd / &` leave the shell as it was. Bash runs
each part of a pipeline in a separate process (a subshell). rshell gives the builtin a copy of its
state instead, throws the copy away afterwards, and puts the current folder back.

<!-- ![pipes](docs/screenshots/11-pipes.png) -->

### Redirects (stage 3)

| Input | What happens |
|---|---|
| `cmd > file` | stdout goes to `file`, which is emptied first |
| `cmd >> file` | stdout is added to the end of `file` |
| `cmd 2> file` | stderr goes to `file`, emptied first |
| `cmd 2>> file` | stderr is added to the end of `file` |
| `cmd &> file` | stdout and stderr both go to `file` |

The file is created if it does not exist. Redirects work for builtins too (`ls > list.txt`,
`cd nope 2> err.txt`), because builtins write to whatever output they are given instead of straight
to the terminal. For programs, the opened file is handed to the child as its stdout or stderr, so the
program writes into the file directly.

<!-- ![redirects](docs/screenshots/12-redirects.png) -->

### Aliases (stage 4)

```
~ $ alias ll='ls -l'
~ $ ll src
-       1234 ast.rs
...
~ $ alias ls='ls -a'
~ $ unalias ll
```

An alias replaces the first word of a command, like in bash. The alias text is parsed with the same
grammar, so `alias ll='ls -l'` gives the command `ls` with the argument `-l`, followed by the rest of
the typed words. An alias can use its own name (`alias ls='ls -a'`): each name is replaced only once
per command, so this cannot loop. One alias can point to another (`alias l=ll`). A quoted first word
(`'ls'`) skips the alias.

<!-- ![aliases](docs/screenshots/13-alias.png) -->

### Variables (stage 6)

| Input | What happens |
|---|---|
| `X=hello` | Sets a shell variable. Programs do not see it |
| `echo $X ${X}` | Replaced by the value. An unset variable gives nothing |
| `echo $?` | The exit status of the last command |
| `export X` | Programs started from now on see `X` |
| `export Y=1` | Sets `Y` and exports it |
| `Z=1 cmd` | `cmd` sees `Z=1`, the shell does not keep it |
| `unset X` | Removes `X`. Programs do not get it either, even if it came from the environment |
| `echo '$X'` | Single quotes: no replacement, prints `$X` |
| `X=$(cmd)` | Runs `cmd` and stores what it printed, without the newlines at the end |
| `echo "$(cmd)"` | The output of `cmd` as one argument |
| `echo $X $(cmd)` | Without quotes the value is split at spaces and newlines: `X="a b"` gives two arguments |

Variables that came from the environment (`HOME`, `PATH`, ...) are already exported. Changing one
changes it for programs too.

The shell never changes its own environment with `std::env::set_var`, which is `unsafe` in Rust
2024. Instead, the exported variables are handed to every program the shell starts, and the unset
ones are taken out of each program's environment.

`$(cmd)` can hold a whole line (`$(a | b; c && d)`), and they can be nested. The command runs on a
copy of the shell, the same way as a builtin in a pipe, so `$(cd /tmp; X=1)` changes nothing in the
shell. Its stdout goes into a pipe instead of the terminal, and a thread reads the pipe into a
string while the command runs, so a long output cannot block it.

<!-- ![variables](docs/screenshots/14-variables.png) -->

### Expansion

Every word is expanded just before its command runs.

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
| `$!` | `31531` | Process ID of the newest background job, empty before the first one |
| `"*.rs"`, `'~'` | `*.rs`, `~` | Quoted text is never expanded |
| `$NOPE` / `"$NOPE"` | no argument / one empty argument | Like bash |

`~`, `.` and `*` work only in words with no quotes or `$` in them. Matches are sorted by name. A
folder that does not exist counts as no match, but a folder that cannot be read gives an error
instead of silently matching nothing: `rshell: locked/*: Permission denied (os error 13)`.

<!-- ![expansion](docs/screenshots/07-expansion.png) -->

### Background jobs (stage 7)

```
~ $ sleep 3 &
[1] 31531
~ $ jobs
[1] Running  sleep 3
~ $ echo meanwhile
meanwhile
[1] Done  sleep 3
~ $
```

| Input | What happens |
|---|---|
| `cmd &` | Starts `cmd` and shows the prompt again at once |
| `a & b` | Starts `a` in the background, then runs `b` |
| `a \| b &` | A whole pipeline can run in the background |
| `jobs` | Lists the jobs that are still running |
| `kill $!` | `$!` is the process ID of the newest background job |
| `wait` | Waits until all background jobs have finished |

Before every prompt (and before each line of `-c` or a script) the shell checks, without waiting,
whether a job has finished, and prints
`[1] Done  cmd` (or `[1] Exit N  cmd`). Without this check the finished processes would stay as
zombies. Background jobs read nothing from the terminal (their input is empty), and they run in
their own process group, so Ctrl-C does not reach them.

The `[1] 12345` and `[1] Done` lines are printed only in an interactive shell, the same as bash.

<!-- ![background jobs](docs/screenshots/15-jobs.png) -->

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
| `echo > /root/x` | `rshell: /root/x: Permission denied (os error 13)` |
| `alias nope` | `rshell: alias: nope: not found` |
| `unalias nope` | `rshell: unalias: nope: not found` |
| `export 1x=2` | `rshell: export: '1x=2': not a valid identifier` |
| `unset 1x` | `rshell: unset: '1x': not a valid identifier` |

`ls` with several paths reports a bad one and still lists the others. In a pipeline, a command that
cannot start is reported and the other commands still run.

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
| 128 + N | The program was killed by signal N, such as 130 for Ctrl-C (SIGINT, 2) |

A program that exits normally passes its own code on, so `false` gives 1.

When the shell itself quits, it returns the code given to `exit`, or the last status if it was
`exit` without a number or Ctrl-D. Only the low 8 bits reach the OS, so `exit 256` gives 0, the
same as bash.

<!-- ![exit codes](docs/screenshots/05-exit-codes.png) -->

## Tests (stage 5)

`tests/run.sh` is a POSIX `sh` script with 10 tests. Each test feeds a few lines to the shell binary
on stdin and compares everything it prints with the expected text.

```
$ cargo build --release && ./tests/run.sh
ok   cd + pwd
ok   ls, ls -a
...
10 tests, all passed
```

| Test | What it checks |
|---|---|
| cd + pwd | `cd DIR`, `cd` alone goes to `$HOME`, `pwd` |
| ls, ls -a | Sorted names, one per line in a pipe, hidden files only with `-a` |
| glob | `*` and `?`, no match keeps the word, quotes stop expansion |
| tilde and dot | `~`, `~/x`, `./file` |
| pipes | Three programs in a pipe, a builtin in a pipe, `cd` and `exit` in a pipe have no effect |
| redirects | `>`, `>>`, `2>` |
| chaining | `&&`, `\|\|`, `;`, `$?` |
| alias | Defining, using, an alias with its own name, `unalias` |
| variables | Shell variables, `${X}`, `'$X'`, `export`, `X=1 cmd`, `unset` (also of `$HOME`) |
| background | `&` does not wait, `wait` does, `kill $!` |

The tests only run the binary and never call the Rust code, so the binary can be swapped:
`SHELL_BIN=/bin/bash ./tests/run.sh` runs the same tests against bash. Bash passes all of them
except "tilde and dot" (bash does not expand `.`) and "alias" (bash expands aliases only when it is
interactive). That is a good check that the tests describe real shell behaviour.

The script is written in `sh` and not in Rust on purpose, as the teacher recommended: in a Rust test
it is too easy to call internal functions instead of running the binary.

`cargo test` also runs 13 parser tests (`tests/parser_tests.rs`) and 2 highlighter tests (in
`src/helper.rs`).

`tests/tests.nu` is the teacher's grading script, copied from the course repository. It has 30
tests and needs nushell (`cargo install nu --version 0.113.1 --locked` works with Rust 1.94). Give it
an absolute path, because one test starts the shell from inside itself:

```
$ cargo build --release && nu tests/tests.nu $PWD/target/release/rshell
...
30/30 tests passed
```

<!-- ![tests](docs/screenshots/16-tests.png) -->

## Code overview

The code is split into a library (`src/lib.rs` and the modules) and a small `src/main.rs` with the
loop. That way the tests in `tests/` can use the modules directly.

```
main.rs   read a line (rustyline)
   │
   ▼
parser.rs + shell.pest   text -> tree (List / Pipeline / Command / Word)     ast.rs: the types
   │
   ▼
exec.rs   run_list: ; && || &
   │        └ run_pipeline
   │             ├ expand.rs: aliases, $VAR, ~ . *  -> plain strings
   │             ├ one command:  builtins.rs, or spawn a program
   │             └ several:      connect them with pipes
   ▼
shell.rs  state kept between lines: variables, aliases, $?, jobs
```

### `src/lib.rs`: the library

- Declares the modules (`pub mod ast;` and so on). `main.rs` and the tests use the shell through it.

### `src/ast.rs`: the tree types

- `List`: the whole line, a first pipeline plus `(ChainOp, Pipeline)` pairs.
- `ChainOp`: `Seq` (`;` or `&`), `And` (`&&`), `Or` (`||`).
- `Pipeline`: the commands joined by `|`, and `background` for a `&` after it.
- `Command`: assignments, words and redirects of one command.
- `Word` and `WordPart`: one argument made of `Plain`, `Quoted` and `Var` parts.
- `Redirect` and `RedirectKind`: the operator (`Out`, `Append`, `Err`, `ErrAppend`, `Both`) and
  the target word.

### `src/main.rs`: the loop

- `main`: installs the Ctrl-C handler, picks the mode from the arguments (interactive, `-c`, script)
  and returns the exit code.
- `repl`: the interactive loop. Sets up rustyline, loads the history, then reads and runs lines
  until `exit` or Ctrl-D, and saves the history.
- `run_script`: reads a file and runs it with `run_text`.
- `run_text`: runs text line by line (for `-c` and scripts).
- `save_history`: creates the history folder if needed and writes the file.
- `on_sigint`: the empty SIGINT handler.
- `install_sigint_handler`: registers it with `sigaction`. `SA_RESTART` makes a read or wait that
  Ctrl-C interrupted continue instead of failing.
- `run_line`: parses one line and runs it. A syntax error is printed and sets `$?` to 2.
- `prompt`: builds the prompt text from the current folder, with `$HOME` shown as `~`.
- `history_path`: finds the history file in the XDG state folder.

### `src/helper.rs`: rustyline helper

- `ShellHelper::new`: collects the command names (builtins and `$PATH` programs) once at startup.
- `set_aliases`: gives the helper the current alias names before each prompt.
- `is_known_command`: decides green or red for a command name.
- `path_commands`: lists the executable files in every `$PATH` folder.
- `complete_command`, `word_start`, `is_command_position`: find the word under the cursor and
  complete a command name.
- `complete` (trait `Completer`): commands for the first word, file names for the others.
- `word_len`, `paint_argument`, `is_assignment`: small helpers for colouring.
- `highlight` (trait `Highlighter`): colours the line while it is typed. It uses its own simple
  scanner, because the line is usually unfinished and the grammar would reject it.
- `hint` (trait `Hinter`): the grey suggestion from history.

### `src/shell.pest` and `src/parser.rs`: parsing

- `shell.pest`: the grammar, one rule per piece of the tree (`list`, `pipeline`, `command`,
  `assignment`, `redirect`, `word` and the parts of a word).
- `parse`: runs the grammar on a line and builds the tree. Gives nothing for a blank line.
- `syntax_error`: turns pest's error into a short message with the character where parsing stopped.
- `unclosed_quote`: finds a quote that was opened but not closed, for a clearer message.
- `build_list`, `build_chain_op`, `build_pipeline`, `build_command`, `build_assignment`,
  `build_word`, `build_variable`, `build_redirect`, `build_redirect_kind`: one function per grammar
  rule. Each takes what pest matched and returns the `ast.rs` type. `build_word` also cuts off the
  quotes, and `build_list` turns `&` into the background flag.

The parser only builds the tree: nothing is expanded or run there.

### `src/expand.rs`: expansion

- `expand_command`: expands the aliases, then all words, assignment values and redirect targets of
  one command.
- `expand_aliases`: replaces the first word with its alias, again and again, each name once.
- `first_plain_word`: the first word, if it has no quotes or `$`.
- `parse_alias`: parses an alias text into a command.
- `expand_word`: a word with only unquoted text goes to `expand_plain`. Any other word is glued
  together from its parts, with no globbing.
- `expand_parts`: glues the parts of a word, putting in the values of `$VAR`s.
- `expand_plain`: expands one word: `~`, then `.`, then the glob if the word has `*` or `?`.
- `expand_tilde`, `expand_dot`: replace `~` or `.` at the start.
- `lookup_var`: the value of one variable, or `$?`.
- `glob`: lists the folder, keeps the matching names and sorts them. No match gives the pattern
  back.
- `matches`, `match_from`: check one name against a pattern. `*` tries every possible length until
  the rest of the pattern fits.

### `src/exec.rs`: running commands

- `run_list`: runs the pipelines of a line, using `$?` to decide on `&&` and `||`.
- `run_pipeline`: expands the commands of one pipeline, then runs it as one command, a pipe or a
  background job.
- `run_single`: runs one command: a bare assignment, a builtin or a program.
- `run_builtin_to`: runs a builtin with its output going to the terminal, a file or a buffer.
- `run_builtin_isolated`: runs a builtin of a pipe or background job on a copy of the shell, so
  it cannot change the real one.
- `wait_child`: waits for a program and returns its status.
- `run_piped`: runs a pipeline and waits for all of it.
- `start_piped`: starts every command of a pipeline and connects them.
- `feed_pipe`: puts a builtin's output into a pipe for the next command.
- `run_background`: starts a pipeline without waiting and stores it as a job.
- `reap_jobs`: collects finished jobs before each prompt.
- `spawn`: builds the `std::process::Command` with the arguments, environment and input/output.
- `spawn_error`: turns a failed start into "command not found" (127) or "permission denied" (126).
- `open_redirects`, `open_file`: open the files for `>`, `>>`, `2>`, `2>>`, `&>`.
- `status_code`: turns the program's exit status into the number for `$?`.
- `report`: prints an error with the `rshell:` prefix and returns its exit code. Every error from
  running a line goes through it; `main.rs` prints its own few startup and history errors.

### `src/builtins.rs`: builtins

- `is_builtin`: checks a name against the list of builtins.
- `run_builtin`: calls the builtin named by the first word and prints its error, if any.
- `cd`, `pwd`, `exit`: change the folder, print it, ask the loop to stop.
- `ls`, `list_dir`, `print_entries`, `type_char`: read the options, read each folder, print the
  names in the right layout.
- `alias`, `unalias`: list, show, define and remove aliases.
- `export`, `unset`: list, export or remove variables.
- `jobs`, `wait`: list or wait for background jobs.
- `write_error`: a small helper that turns a failed write into an error with the builtin's name.

Builtins write to the `out` and `err` they are given, not straight to the terminal, so redirects and
pipes work with them.

### `src/shell.rs`: shell state

- `Shell::new`: empty state, with `$?` = 0 and no exit requested.
- `get_var`, `set_var`: read and set shell variables. Lookup falls back to the environment.
- `unset`, `removed_vars`: remove a variable, and list the removed names that are still in the
  shell's own environment, so `spawn` can take them out of each child's environment.
- `export`, `exported_vars`: mark variables for child programs and list them.
- `get_alias`, `set_alias`, `remove_alias`, `aliases`, `alias_names`: store aliases.
- `add_job`: stores a background job and gives it a number.
- `subshell`: a copy of the state (without jobs) for a builtin in a pipe or background job.
- `is_valid_name`: checks a variable name (a letter or `_`, then letters, digits or `_`).

### `src/error.rs`: errors

- `ShellError`: one enum for everything that can go wrong. The variants are `Parse`, `Usage`,
  `CommandNotFound`, `NotExecutable`, `Failure` and `Io`, and an `Io` error carries what the
  shell was doing (`"cd: nope"`).
- `status`: turns an error into its exit code.
- `Display`: turns an error into the message printed on stderr.

## Known limits

- An alias with operators in it (`alias x='ls | wc'`) is refused: only one simple command per
  alias.
- `jobs` inside a pipe (`jobs | cat`) lists nothing, because the builtin gets a copy of the shell
  without the jobs.
- An error from a program that cannot start (`nope 2> err`) goes to the terminal, not to the `2>`
  file.
- `jobs` may still list a job that has just finished, until the next prompt collects it. There is no
  `fg`, `bg` or `kill %1` (but `kill $!` works).
- No backslash escapes (`echo a\ b`, `"\$X"`) and no `<` input redirect.
- After `X=$(false)`, `$?` is 0 (bash gives the status of the command inside). An empty `$()` is a
  syntax error, and `$(...)` cannot go over several lines.
- Only words with no quotes at all are split: `"a"$X` with `X="b c"` stays one argument `ab c`
  (bash gives `ab` and `c`). The split result is not globbed either.
- `~`, `.` and `*` are not expanded in words that also have quotes or `$`: `~/"my dir"` stays as it
  is. Wildcards work only in the last part of a path: `src/*.rs` works, `*/main.rs` does not.
- `~user` (another user's home folder) is not expanded.
- File names that are not valid UTF-8 are skipped by the glob, because arguments are stored as
  `String`.
- Lines read from a pipe are read ahead in blocks, so a program that reads stdin (`cat` with no
  arguments) may miss lines the shell already read.
- `ls -a` does not show `.` and `..`, because `read_dir` does not return them. `ls -l` shows only
  the type, size and name. `ls` sorts by bytes, so capital letters come first.
- `exit abc` prints an error and keeps the shell running. Bash prints the error and exits with 2.
- System error messages end with Rust's `(os error N)`. `libc::strerror` could remove it, but I
  use `libc` only for Ctrl-C.
