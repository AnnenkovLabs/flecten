//! Getting to know the user on the first evening: the model looks around with a read-only shell and writes notes.

use crate::{action::{Note, Part}, head::{Head, Out}, words::Word};
use futures_channel::oneshot;
use serde_json::{Value, json};
use std::{env, io::Read, path::PathBuf, process::{Command, Stdio}, rc::Rc, time::{Duration, Instant}};

/// After so many answers it has to write what it knows.
const LOOKING: usize = 9;
const ANSWERS: usize = 14;
const OUTPUT: usize = 6000;
const PATIENCE: Duration = Duration::from_secs(40);

/// Folders that are empty and files that do not exist for the commands.
const HIDDEN: &[&str] = &[".ssh", ".gnupg", ".password-store", ".aws", ".kube", ".local/share/keyrings", ".local/share/kwalletd",
    ".config/op", ".config/gh", ".config/flamewake.env", ".config/1Password", ".config/Bitwarden", ".config/KeePassXC", ".thunderbird", ".local/share/TelegramDesktop", ".netrc", ".git-credentials", "Library/Keychains", "Library/Messages", "Library/Mail"];
/// Passwords and sessions of browsers lie next to the history, in every profile.
const PROFILES: &[&str] = &[".mozilla", ".config", ".librewolf", ".zen", ".var/app", "Library/Application Support"];
const SECRET: &[&str] = &["cookies.sqlite", "cookies.sqlite-wal", "logins.json", "key4.db", "Cookies", "Login Data", "Login Data For Account", "Web Data", "Local State", "formhistory.sqlite"];

fn secrets(dir: PathBuf, depth: usize, found: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let Ok(kind) = e.file_type() else { continue };
        if kind.is_file() && e.file_name().to_str().is_some_and(|n| SECRET.contains(&n)) { found.push(e.path()) }
        else if kind.is_dir() && depth > 0 { secrets(e.path(), depth - 1, found) }
    }
}

pub enum News { Doing(String), Note(Note) }

/// Calls `news` while it works. Dropping the future ends it.
pub async fn run(head: Rc<Head>, lang: &str, known: &str, news: impl Fn(News)) -> Result<(), Result<Word, String>> {
    if cfg!(windows) { return Err(Ok(Word::NoStudy)) }
    let system = format!("{}\n\nThe system: {}. The language of the notes: {lang}.\n\n## Notes that exist already\n\n{known}",
        include_str!("../prompts/study.md"), env::consts::OS);
    let mut messages = vec![json!({"role":"system","content":system}), json!({"role":"user","content":"Get to know me."})];
    for answer in 0..ANSWERS {
        if answer == LOOKING { messages.push(json!({"role":"user","content":"Enough looking. Write all remaining notes now, in this answer."})) }
        let (mut text, mut parts) = (String::new(), vec![]);
        let inside = messages.iter().map(Value::to_string).collect::<Vec<_>>().join(",");
        head.study(&inside, &mut |out| match out {
            Out::Text(t) => text.push_str(&t),
            Out::Part(p) => parts.push(p),
            // Only `think` asks again.
            Out::Again => {}
        }).await.map_err(|e| if let Some(word) = e.refused { Ok(word) } else { Err(e.to_string()) })?;
        if parts.is_empty() { return Ok(()) }
        let (mut calls, mut running) = (vec![], vec![]);
        for part in parts {
            let (name, args, result) = match part {
                Part::Bash { doing, command, .. } => {
                    news(News::Doing(doing.clone()));
                    let (tx, rx) = oneshot::channel();
                    let line = command.clone();
                    std::thread::spawn(move || { let _ = tx.send(shell(&line)); });
                    ("bash", json!({"doing":doing,"command":command}), Err(rx))
                }
                Part::Note(n) => {
                    let args = json!({"text":n.text,"when":n.when});
                    news(News::Note(n));
                    ("note", args, Ok("saved".to_string()))
                }
                Part::Bad { why, .. } => ("bash", json!({}), Ok(format!("error: {why}"))),
                _ => continue,
            };
            let id = format!("s{}_{}", messages.len(), calls.len());
            calls.push(json!({"type":"function","id":id,"function":{"name":name,"arguments":args.to_string()}}));
            running.push((id, result));
        }
        messages.push(json!({"role":"assistant","content":text,"tool_calls":calls}));
        for (id, result) in running {
            let content = match result { Ok(s) => s, Err(rx) => rx.await.unwrap_or_default() };
            messages.push(json!({"role":"tool","tool_call_id":id,"content":content}));
        }
    }
    // shortcut: after ANSWERS answers the study ends as a success even while the model is still writing, raise it when evenings end with notes missing
    Ok(())
}

/// One command that can read but not write, connect or see secrets.
fn shell(line: &str) -> String {
    let home = env::home_dir().unwrap();
    let mut hidden: Vec<PathBuf> = HIDDEN.iter().map(|p| home.join(p)).filter(|p| p.exists()).collect();
    for p in PROFILES { secrets(home.join(p), 5, &mut hidden) }
    let mut c;
    if cfg!(target_os = "macos") {
        let secrets: String = hidden.iter().map(|p| format!("(subpath {p:?})")).collect();
        c = Command::new("sandbox-exec");
        c.arg("-p").arg(format!("(version 1)(allow default)(deny network*)(deny file-write*)(allow file-write* (subpath \"/private/tmp\") (subpath \"/dev\"))(deny file-read* (subpath \"/nowhere\"){secrets})"));
    } else {
        c = Command::new("bwrap");
        c.args(["--ro-bind", "/", "/", "--dev", "/dev", "--proc", "/proc", "--tmpfs", "/tmp", "--tmpfs", "/run", "--unshare-net", "--unshare-pid", "--unshare-ipc", "--die-with-parent", "--new-session"]);
        // A home folder inside /tmp would be gone.
        c.arg("--ro-bind").arg(&home).arg(&home);
        for p in hidden {
            if p.is_dir() { c.arg("--tmpfs").arg(p); } else { c.args(["--ro-bind", "/dev/null"]).arg(p); }
        }
    }
    c.args(["bash", "-c", line]).current_dir(&home).env_remove("FIREWORKS_API_KEY")
        .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = match c.spawn() { Ok(child) => child, Err(e) => return format!("error: {e}") };
    let read = |mut pipe: Box<dyn Read + Send>| std::thread::spawn(move || {
        let mut all = vec![];
        let mut piece = [0; 8192];
        while let Ok(n @ 1..) = pipe.read(&mut piece) { if all.len() < OUTPUT * 4 { all.extend_from_slice(&piece[..n]) } }
        String::from_utf8_lossy(&all).into_owned()
    });
    let (out, err) = (read(Box::new(child.stdout.take().unwrap())), read(Box::new(child.stderr.take().unwrap())));
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.code().map_or("killed".into(), |c| c.to_string()),
            _ if start.elapsed() > PATIENCE => { let _ = child.kill(); let _ = child.wait(); break format!("stopped after {} s", PATIENCE.as_secs()) }
            _ => std::thread::sleep(Duration::from_millis(20)),
        }
    };
    let (out, err) = (out.join().unwrap_or_default(), err.join().unwrap_or_default());
    let cut = |s: &str, n: usize| s.chars().take(n).collect::<String>();
    let mut text = cut(out.trim_end(), OUTPUT);
    if !err.trim().is_empty() { text.push_str("\n[errors] "); text.push_str(&cut(err.trim(), 800)) }
    if status != "0" { text.push_str(&format!("\n[exit {status}]")) }
    if text.is_empty() { "[no output]".into() } else { text }
}

#[cfg(target_os = "linux")]
#[test]
fn shell_cannot_write_or_connect() {
    let home = env::home_dir().unwrap();
    let probe = format!("flamewake-probe-{}", std::process::id());
    assert!(shell(&format!("touch {probe} && echo wrote")).contains("Read-only"));
    assert!(!home.join(&probe).exists());
    assert!(!shell("cat < /dev/tcp/1.1.1.1/53 && echo connected").contains("connected"));
    assert_eq!(shell("echo one; echo two > /tmp/a; cat /tmp/a"), "one\ntwo");
}
