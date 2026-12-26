//! How a shell line is split into commands, and the files it names.

use std::path::{Path, PathBuf};

use fl_base::paths::home_dir;
use fl_policy::{RedirectOp, is_assignment, parse_shell, program_name, shell_paths, ssh_resources};

fn argv(line: &str) -> Vec<Vec<String>> {
    let commands = parse_shell(line).commands;
    commands
        .iter()
        .map(|command| command.argv.iter().map(|word| word.value.clone()).collect())
        .collect()
}

fn names(line: &str) -> Vec<String> {
    argv(line)
        .into_iter()
        .filter_map(|words| words.into_iter().next())
        .collect()
}

fn paths(line: &str) -> Vec<PathBuf> {
    shell_paths(line, &rooted("/work"))
}

/// A path as the system completes it: on the present drive of Windows.
fn rooted(path: &str) -> PathBuf {
    fl_base::paths::resolve(Path::new(path))
}

#[test]
fn splits_lists_pipelines_and_subshells_into_simple_commands() {
    let expected: [&[&str]; 6] = [
        &["a", "1"],
        &["b", "2"],
        &["c"],
        &["d"],
        &["e"],
        &["f", "g"],
    ];
    assert_eq!(argv("a 1 && b 2 || c; d | e & (f g)"), expected);
}

#[test]
fn removes_quotes_and_keeps_operators_inside_quotes_as_text() {
    assert_eq!(
        argv(r#"echo "a && b" 'c; d' e\ f"#),
        [["echo", "a && b", "c; d", "e f"]]
    );
}

#[test]
fn finds_commands_in_substitutions_and_scripts() {
    let found = names(r#"echo $(rm -rf build) `ls` && bash -c "git clean -fd""#);
    for name in ["echo", "rm", "ls", "bash", "git"] {
        assert!(
            found.iter().any(|program| program == name),
            "{name} in {found:?}"
        );
    }
}

#[test]
fn marks_expansions_globs_and_open_quotes() {
    let parsed = parse_shell(r#"rm $HOME/x *.log "lit*""#);
    let flags: Vec<_> = parsed.commands[0].argv[1..]
        .iter()
        .map(|word| (word.expands, word.glob))
        .collect();
    assert_eq!(flags, [(true, false), (false, true), (false, false)]);
    assert!(parsed.complete);
    assert!(!parse_shell("echo \"open").complete);
}

#[test]
fn separates_assignments_and_redirections_from_the_words() {
    let parsed = parse_shell("FOO=1 BAR=2 make all > out.txt 2>&1");
    let command = &parsed.commands[0];
    assert_eq!(command.assignments, ["FOO=1", "BAR=2"]);
    assert_eq!(
        argv("FOO=1 BAR=2 make all > out.txt 2>&1"),
        [["make", "all"]]
    );
    let ops: Vec<_> = command
        .redirects
        .iter()
        .map(|redirect| redirect.op)
        .collect();
    assert_eq!(ops, [RedirectOp::Write, RedirectOp::DuplicateOutput]);
    assert!(is_assignment("A_1=x"));
    assert!(!is_assignment("=x"));
    assert!(!is_assignment("1A=x"));
}

#[test]
fn normalizes_program_names() {
    assert_eq!(program_name("/usr/bin/RM"), "rm");
    assert_eq!(program_name("C:\\Tools\\git.exe"), "git");
}

#[test]
fn words_that_group_commands_do_not_hide_the_program() {
    for line in [
        "for x in a b; do rm x; done",
        "for x do rm x; done",
        "if true; then A=1 rm x; fi",
        "{ A=1 rm x; }",
        "A+=1 rm x",
        "A[0]=1 B[$i]+=2 rm x",
        "function f { rm x; }; f",
        "! rm x",
        "case a in a) rm x;; esac",
        "echo $(case a in a) rm x;; esac)",
        "echo \"$(case a in a) rm x;; esac)\"",
        "while read -r f; do rm x; done < list",
    ] {
        assert!(
            argv(line).contains(&vec!["rm".into(), "x".into()]),
            "{line}: {:?}",
            argv(line)
        );
    }
}

#[test]
fn here_documents_are_data_except_for_the_commands_bash_runs_in_them() {
    assert_eq!(names("cat <<'END'\n$(rm x)\nEND\nls"), ["cat", "ls"]);
    assert_eq!(
        names("cat <<END\ntext '$(rm x)'\nEND\nls"),
        ["cat", "ls", "rm"]
    );
    assert_eq!(names("cat <<-END\n\tEND\nls"), ["cat", "ls"]);
    // The dash belongs to the word here, so the text goes on to `-END`.
    assert_eq!(names("cat << -END\nEND\nls\n-END\nwc"), ["cat", "wc"]);
    assert!(!parse_shell("cat <<END\ntext").complete);
}

#[test]
fn a_line_that_nests_without_end_is_not_understood() {
    let line = "$(".repeat(5000) + "rm x" + &")".repeat(5000);
    assert!(!parse_shell(&line).complete);
    let line = "echo \"$(case x in ".repeat(200);
    assert!(!parse_shell(&line).complete);
}

#[test]
fn names_the_files_of_a_line() {
    let home = home_dir();
    let cases: [(&str, Vec<PathBuf>); 10] = [
        (
            "cat /etc/passwd ../x src/a ./b",
            vec!["/etc/passwd".into(), "/x".into(), "/work/b".into()],
        ),
        ("cat ~/notes.txt", vec![home.join("notes.txt")]),
        ("ls ..", vec!["/".into()]),
        ("cat a/../../b c..d", vec!["/b".into()]),
        ("cat /etc/*.conf", vec!["/etc".into()]),
        ("echo x >& /srv/log", vec!["/srv/log".into()]),
        ("echo x 2>&1 > /dev/null", vec![]),
        (
            "OUT=/srv/a make --prefix=/opt/b",
            vec!["/opt/b".into(), "/srv/a".into()],
        ),
        (
            "cat \"~\\.ssh\\config\" > NUL",
            vec![home.join(".ssh").join("config")],
        ),
        ("cat << /srv/end\n/srv/end", vec![]),
    ];
    for (line, expected) in cases {
        let expected: Vec<_> = expected
            .iter()
            .map(|path| fl_base::paths::resolve(path))
            .collect();
        assert_eq!(paths(line), expected, "{line}");
    }
}

#[test]
fn what_runs_on_the_other_side_of_ssh_names_no_local_file() {
    let line = r#"ssh -vv -p 2222 -i /keys/id -o UserKnownHostsFile=/keys/hosts user@host 'cd /workspace && python -c '\''open("/data/frame", "w").write("x")'\''' > /local/output"#;
    assert_eq!(
        paths(line),
        ["/keys/id", "/keys/hosts", "/local/output"].map(rooted)
    );
    let line = "ssh -o 'ProxyCommand=cat /local/proxy' host 'cat /remote/file'";
    assert_eq!(paths(line), [rooted("/local/proxy")]);
    let line = r#"ssh host "cat $(cat /local/substitution) /remote/file""#;
    assert_eq!(paths(line), [rooted("/local/substitution")]);
    assert_eq!(
        paths("ssh -i/keys/id -- host '/remote/thing'"),
        [rooted("/keys/id")]
    );
    let argv = &parse_shell("ssh -p 22 me@host ls").commands[0].argv;
    assert_eq!(
        ssh_resources(argv).unwrap().destination.as_deref(),
        Some("me@host")
    );
    assert_eq!(
        ssh_resources(&parse_shell("scp a b").commands[0].argv),
        None
    );
}
