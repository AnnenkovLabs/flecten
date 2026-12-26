//! Lines that only read.

use fl_policy::is_read_only_command;

/// Each of these makes bash 5.3 run a command or write a file.
const WRITES: [&str; 40] = [
    "echo $(( $(touch x) ))",
    "echo \"$(( `touch x` ))\"",
    "echo $((touch x) )",
    "echo $((touch x); echo 1)",
    "echo $(( '$(touch x)' ))",
    "echo $((1 + $((2 + $(touch x)))))",
    "echo $(($(echo 'a[$(touch x)]')))",
    "true 'a[$(touch x)]'; echo $((_))",
    "z='a[$(touch x)]'; echo $((z))",
    "PATH=.; ls",
    "echo ${ touch x; }",
    "echo \"${| touch x; }\"",
    "echo ${x:- #}; touch x",
    "echo \"$(echo ${x:-)}; touch x)\"",
    "echo ${a['$(touch x)']}",
    "echo ${HOME:'a[$(touch x)]'}",
    "echo ${!_}",
    "echo ${z:='$(touch x)'} ${z@P}",
    "echo $['$(touch x)']",
    "echo $'\\''; touch x #'",
    "echo \"$(echo # )\ntouch x\n)\"",
    "echo \"$(case a in a) touch x;; esac)\"",
    "echo \"$\\\n(touch x)\"",
    "echo a\r#; touch x",
    "echo `echo \\`touch x\\``",
    "test -v 'a[$(touch x)]'",
    "printf -v 'a[$(touch x)]' y",
    "o=-v; test $o 'a[$(touch x)]'",
    "[[ echo -eq 'a[$(touch x)]' ]]",
    "sort {-o,x} /dev/null",
    "echo ${x:-<(touch x)}",
    "true 'a[$(touch x)]'; ((ls - _))",
    "find . {-exec,touch} x \\;",
    "function ls { touch x; }; ls",
    "for x do touch x; done",
    "case a in esac > x",
    "cat <<END\n'$(touch x)'\nEND",
    "ls > x",
    "git log --output=x",
    "git branch new",
];

#[test]
fn a_command_hidden_in_any_expansion_is_a_change() {
    let missed: Vec<_> = WRITES
        .into_iter()
        .filter(|line| is_read_only_command(line))
        .collect();
    assert_eq!(missed, [""; 0]);
}

#[test]
fn plain_arithmetic_parameters_and_continuations_still_read() {
    let refused: Vec<_> = [
        "echo $((1+2))",
        "echo $(( (1+2) * 3 ))",
        "echo \"${HOME:-/tmp}/a\" ${#PATH} ${PATH%%:*}",
        "printf '%s\\n' \"$HOME\"",
        "test -f \"$HOME/a\" && cat a",
        "ls \\\n  -la",
        "git log --format='{%h,%s}'",
        "echo \"$(ls # list\n)\"",
        "echo $'a\\'b'",
        "git -C sub --no-pager diff --stat",
        "git branch -a; git stash list; git remote -v",
        "rg -n x src 2>/dev/null | sort | head -5 2>&1",
        "for f in a b; do cat \"$f\"; done",
    ]
    .into_iter()
    .filter(|line| !is_read_only_command(line))
    .collect();
    assert_eq!(refused, [""; 0]);
}
