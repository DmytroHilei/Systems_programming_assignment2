#!/bin/sh
# SPDX-License-Identifier: MIT
#
# Integration tests: run the compiled shell binary and check what it prints.
#
#   a fresh temp folder with known files (a.txt b.txt c.rs .hidden dir/)
#   for each  check NAME INPUT EXPECTED:
#     INPUT lines --stdin--> rshell --stdout+stderr--> same as EXPECTED?  -> "ok" / "FAIL"
#   at the end: "10 tests, all passed"   (exit code 0, or 1 if any failed)
#
# stdin is not a terminal, so rshell prints no prompt and the output compares exactly.
# Only the binary is used, never the Rust code, so any shell can be tested:
#   cargo build --release && ./tests/run.sh
#   SHELL_BIN=./target/debug/rshell ./tests/run.sh
#   SHELL_BIN=/bin/bash ./tests/run.sh   (bash fails "tilde and dot": it does not expand .,
#                                         and "alias": it expands aliases only interactively)

BIN=${SHELL_BIN:-./target/release/rshell} # ${X:-default}: X if set, else the default
fail=0
count=0

if [ ! -x "$BIN" ]; then # -x: the file exists and can be run
    echo "no shell binary at $BIN (build it, or set SHELL_BIN)" >&2
    exit 2
fi
BIN=$(cd "$(dirname "$BIN")" && pwd)/$(basename "$BIN") # Absolute: the tests cd around

# check NAME INPUT EXPECTED: feed INPUT, pass if the output is exactly EXPECTED.
#   check "chaining" "false || echo or" "or"   -> ok   chaining
# $(...) drops the output's trailing newlines, so the expected text is written without one.
check() {
    count=$((count + 1))
    out=$(printf '%s\n' "$2" | "$BIN" 2>&1) # 2>&1: errors into the same output
    if [ "$out" = "$3" ]; then
        echo "ok   $1"
    else
        echo "FAIL $1"
        # Newlines shown as | so both texts fit on one line each
        echo "     expected: $(printf '%s' "$3" | tr '\n' '|')"
        echo "     got:      $(printf '%s' "$out" | tr '\n' '|')"
        fail=1
    fi
}

# A fresh folder with known files. trap: removed however the script ends.
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir "$tmp/dir"
touch "$tmp/a.txt" "$tmp/b.txt" "$tmp/c.rs" "$tmp/.hidden"
cd "$tmp" || exit 2

# cd changes the shell's own folder, pwd shows it; cd alone goes to $HOME.
check "cd + pwd" "cd dir
pwd
cd
pwd" "$tmp/dir
$HOME"

# ls: sorted names, one per line into a pipe; hidden files only with -a.
check "ls, ls -a" "ls | cat
ls -a dir/.. | grep hid" "a.txt
b.txt
c.rs
dir
.hidden"

# * and ? match file names, sorted; no match keeps the word; quotes stop expansion.
check "glob" 'echo *.txt ?.rs
echo *.zzz "*.txt"' "a.txt b.txt c.rs
*.zzz *.txt"

# ~ is $HOME, . at the start is the current folder.
check "tilde and dot" "echo ~ ~/x
echo ./a.txt" "$HOME $HOME/x
$tmp/a.txt"

# Pipes between programs and with builtins; a builtin in a pipe cannot change the shell
# (it runs on a copy, like bash's subshell): cd and exit there have no effect.
check "pipes" "printf 'b\na\nc\n' | sort | head -2
ls | grep rs
cd dir | cat
exit 3 | cat
pwd" "a
b
c.rs
$tmp"

# > truncates, >> appends, 2> catches errors.
check "redirects" "echo one > out
echo two >> out
cat out
echo again > out
cat out
ls missing 2> err
cat err | grep -c missing" "one
two
again
1"

# && runs on success, || on failure, ; always; $? is the last status (\$ = a literal $).
check "chaining" "true && echo and
false && echo never
false || echo or
false; echo status \$?" "and
or
status 1"

# An alias replaces the first word; it may use its own name; unalias removes it.
check "alias" "alias hi='echo hello'
hi world
alias ls='ls -a'
ls | grep hid
unalias hi
hi" "hello world
.hidden
rshell: hi: command not found" # The error text is rshell's own

# X=1 stays in the shell, export passes it to programs, Y=only cmd is for cmd only,
# unset removes variables (also ones from the environment, like HOME).
check "variables" "X=1
echo \$X \"\${X}2\" '\$X'
sh -c 'echo [\$X]'
export X
sh -c 'echo [\$X]'
Y=only sh -c 'echo \$Y'
echo [\$Y]
unset X HOME
echo [\$X] [\$HOME]
sh -c 'echo [\$X] [\$HOME]'" "1 12 \$X
[]
[1]
only
[]
[] []
[] []"

# & runs in the background (the next command does not wait), wait collects it;
# $! is the job's process ID, so kill $! stops the sleep and wait returns at once.
check "background" "sh -c 'sleep 0.3; echo late' &
echo early
wait
sleep 5 &
kill \$!
wait
echo after kill" "early
late
after kill"

# Summary line and exit code: 0 if all passed
echo
echo "$count tests, $(if [ $fail = 0 ]; then echo "all passed"; else echo "some FAILED"; fi)"
exit $fail
