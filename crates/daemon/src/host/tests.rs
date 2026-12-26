use super::commands::qr;
use super::flags::Flags;
use super::*;

/// What Bun 1.4 writes for a launch plan.
#[cfg(unix)]
const PLAN: &str = "0e000000020700008070726f66696c6510020000802f70050000806f776e6564090400\
0080706f727405050000000a000080776f726b737061636573010100000000000000020300008063776410040000802f\
6120fc0b00008070726f6a6563746c65737308ffffffffffffffffffffffff";

#[cfg(unix)]
#[test]
fn reads_and_writes_the_plan_of_a_bun_starter() {
    let bytes: Vec<u8> = (0..PLAN.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&PLAN[at..at + 2], 16).unwrap())
        .collect();
    let plan = serde_json::json!({
        "profile": "/p", "owned": true, "port": 5,
        "workspaces": [{ "cwd": "/a ü", "projectless": false }],
    });
    assert_eq!(ipc::decode(&bytes), Some(plan.clone()));
    assert_eq!(ipc::encode(&plan), bytes);
}

fn io() -> HostIo {
    HostIo {
        out: Arc::new(|_| {}),
        err: Arc::new(|_| {}),
        cwd: std::env::temp_dir(),
        profile: None,
        stop: Abort::new(),
    }
}

fn parse(args: &[&str]) -> Result<Flags> {
    let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
    Flags::parse(&args, &io())
}

#[test]
fn flags_keep_a_server_apart_and_name_what_is_wrong() {
    assert!(parse(&[]).unwrap().profile.ends_with(".flecten"));
    let server = parse(&["--server"]).unwrap().profile;
    assert!(!server.ends_with(".flecten"));
    let message = |args: &[&str]| parse(args).unwrap_err().message;
    assert_eq!(
        message(&["--port", "70000"]),
        "Invalid --port: expected 0 to 65535"
    );
    assert_eq!(
        message(&["--retain", "x"]),
        "Invalid --retain: expected clients or always"
    );
    assert_eq!(message(&["--what"]), "Unknown option: --what");
    assert_eq!(message(&["--cwd"]), "Missing value for --cwd");
}

#[test]
fn draws_a_code_as_half_blocks() {
    let drawn = qr("http://192.168.0.2:4318/#code").unwrap();
    let lines: Vec<&str> = drawn.lines().collect();
    assert!(
        lines
            .iter()
            .all(|line| line.chars().count() == lines[0].chars().count())
    );
    assert!(lines[0].starts_with('█'));
}

/// Runs `flecten host ARGS` for a profile: its exit code, output and complaints.
async fn cli(
    profile: &std::path::Path,
    cwd: &std::path::Path,
    args: &[&str],
) -> (u8, String, String) {
    let texts = [
        Arc::new(std::sync::Mutex::new(String::new())),
        Arc::default(),
    ];
    let printer = |text: &Arc<std::sync::Mutex<String>>| -> Printer {
        let text = text.clone();
        Arc::new(move |line| text.lock().unwrap().push_str(line))
    };
    let io = HostIo {
        out: printer(&texts[0]),
        err: printer(&texts[1]),
        cwd: cwd.to_path_buf(),
        profile: Some(profile.to_string_lossy().into_owned()),
        stop: Abort::new(),
    };
    let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
    let code = run(&args, io).await;
    let [out, err] = texts.map(|text| text.lock().unwrap().clone());
    (code, out, err)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_host_is_driven_from_the_command_line() {
    let (profile, cwd) = (fl_base::testing::temp_dir(), fl_base::testing::temp_dir());
    crate::set_runtime_program("false".into());
    let gone = "flectend is not running for this profile\n";
    assert_eq!(
        cli(&profile, &cwd, &["status"]).await,
        (1, String::new(), gone.into())
    );
    let daemon = crate::start_daemon(crate::DaemonOptions::new(profile.to_path_buf()))
        .await
        .unwrap();

    let (code, out, _) = cli(&profile, &cwd, &["status"]).await;
    let record = fl_daemon_core::locate_daemon(&profile)
        .await
        .unwrap()
        .unwrap()
        .record;
    assert_eq!(code, 0);
    assert!(
        out.contains(&format!("pid {} at {}\n", std::process::id(), record.url)),
        "{out}"
    );
    assert!(
        out.ends_with("\nno open workspaces\n") && out.contains("\nretain "),
        "{out}"
    );
    let (_, out, _) = cli(&profile, &cwd, &["status", "--json"]).await;
    let status: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(
        (&status["url"], &status["workspaces"]),
        (&record.url.as_str().into(), &serde_json::json!([]))
    );
    assert!(!out.contains(&record.token));

    let (code, _, err) = cli(&profile, &cwd, &["start"]).await;
    assert!(
        code == 1 && err.contains("already serves this profile"),
        "{err}"
    );
    let (code, _, err) = cli(&profile, &cwd, &["close"]).await;
    assert!(code == 1 && err.contains("is not open"), "{err}");
    // The runtime of these tests ends at once.
    let (code, _, err) = cli(&profile, &cwd, &["send", r#"{"type":"status"}"#]).await;
    assert!(code == 1 && !err.is_empty());
    for (args, message) in [
        (&["unknown"][..], "Unknown host command: unknown"),
        (&["status", "--verbose"], "Unknown option: --verbose"),
        (&["send"], "send needs a command"),
        (&["send", "{broken"], "not valid JSON"),
        (&["send", "[]"], "must be a JSON object"),
    ] {
        let (code, _, err) = cli(&profile, &cwd, args).await;
        assert!(code == 2 && err.contains(message), "{args:?}: {code} {err}");
    }
    let (code, out, _) = cli(&profile, &cwd, &[]).await;
    assert!(code == 2 && out.contains("flecten host start"));
    assert_eq!(cli(&profile, &cwd, &["--help"]).await.0, 0);

    let (stopped, _) = tokio::join!(cli(&profile, &cwd, &["stop"]), daemon.stopped());
    assert_eq!(stopped, (0, "flectend stopped\n".into(), String::new()));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_computer_that_gives_no_code_says_so() {
    let profile = fl_base::testing::temp_dir();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    std::fs::create_dir(profile.join("remote")).unwrap();
    let config = serde_json::json!({ "port": port, "keepAwake": false }).to_string();
    std::fs::write(profile.join("remote/config.json"), config).unwrap();
    let options = crate::DaemonOptions::new(profile.to_path_buf());
    // A runtime that ends at once: the tests need none.
    crate::set_runtime_program("false".into());
    let daemon = crate::start_daemon(options).await.unwrap();

    let said = Arc::new(std::sync::Mutex::new(String::new()));
    let out = Arc::clone(&said);
    let io = HostIo {
        out: Arc::new(move |text| out.lock().unwrap().push_str(text)),
        profile: Some(profile.to_string_lossy().into_owned()),
        ..io()
    };
    let flags = Flags::parse(&["computer".to_owned(), "--no-code".to_owned()], &io).unwrap();
    assert_eq!(commands::run("remote", &flags, &io).await.unwrap(), 0);
    let reply: serde_json::Value = serde_json::from_str(&said.lock().unwrap()).unwrap();
    assert_eq!(
        (&reply["port"], reply.get("code")),
        (&port.into(), Some(&serde_json::Value::Null))
    );
    daemon.stop().await;
}

#[cfg(unix)]
#[tokio::test]
async fn the_next_host_gets_a_channel_of_its_own() {
    // The version frame and the empty list that the child sends back.
    let script = r#"printf '\001\002\000\000\000\002\015\000\000\000\016\000\000\000\001\000\000\000\000\377\377\377\377' >&$NODE_CHANNEL_FD
[ "$NODE_CHANNEL_SERIALIZATION_MODE" = advanced ]"#;
    let mut command = tokio::process::Command::new("bash");
    command.args(["-c", script]);
    let (mut channel, theirs) = ipc::Channel::offer(&mut command).unwrap().unwrap();
    let mut child = command.spawn().unwrap();
    drop(theirs);
    assert_eq!(channel.receive().await, Some(serde_json::json!([])));
    assert!(child.wait().await.unwrap().success());
    assert_eq!(channel.receive().await, None);
}
