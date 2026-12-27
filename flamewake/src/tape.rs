//! The journal on disk and the messages built from it.

use crate::{agent::sorted, room::{Room, Tell}, settings::data};
use serde::Serialize;
use serde_json::{Value, json};
use std::{collections::VecDeque, fs::{self, File, OpenOptions}, io::Write, path::{Path, PathBuf},
    time::{Instant, SystemTime, UNIX_EPOCH}};

#[derive(Serialize)]
pub struct Call {
    pub call: usize,
    pub name: &'static str,
    pub args: String,
    pub result: String,
    /// How a call of the hand ended, see `Tell::Act`. Other calls have none.
    #[serde(skip_serializing_if = "str::is_empty")]
    pub state: &'static str,
}

/// What happened so far in plain lines, and the short form that stays of it in a long task.
/// They stand in front of the picture: behind it they read as if the picture was older, and the head only asks
/// for a new one. They have no coordinates: the head clicks there again (22 misses of 80, without them 4).
type Lines = Vec<(String, String)>;

pub struct Tape {
    file: File,
    start: Instant,
    lines: Lines,
    history: VecDeque<Tell>,
    memory: Vec<(PathBuf, String, SystemTime, u64)>,
    /// What the user said in the last few phrases.
    recent: VecDeque<String>,
}

fn files(path: &Path, ext: &str) -> Vec<PathBuf> {
    fs::create_dir_all(&path).unwrap();
    let mut paths: Vec<_> = fs::read_dir(path).unwrap().flatten().map(|f| f.path())
        .filter(|p| p.extension().is_some_and(|s| s == ext)).collect();
    paths.sort();
    paths
}

fn journal(path: &Path) -> Vec<Value> {
    // A crash can cut the last line in the middle of a letter. That line is lost, the talk before it is not.
    let bytes = fs::read(path).unwrap_or_default();
    String::from_utf8_lossy(&bytes).lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
}

/// The user said something here, or cleared what was said before.
fn talked(journal: &[Value]) -> bool { journal.iter().any(|v| v["kind"] == "user" || v["kind"] == "clear") }

fn told(out: &mut Lines, text: &str, calls: &[Call]) {
    if let ("answer", answer) = sorted(text) { out.push((format!("You answered: {answer}"), format!("You answered: {answer}"))) }
    for c in calls {
        let args: Value = serde_json::from_str(&c.args).unwrap();
        // The picture is gone after the turn. This sentence is all that the head keeps of it.
        if let Some(seen) = args["seen"].as_str().filter(|s| !s.is_empty()) { out.push((format!("You saw: {seen}"), format!("You saw: {seen}"))) }
        let (did, short) = match c.name {
            "hand" => {
                let doing = args["doing"].as_str().unwrap_or_default();
                let typed: Vec<_> = args["steps"].as_array().into_iter().flatten().filter_map(|s| {
                    if s["text"].is_string() { return Some(s["text"].to_string()) }
                    s["down"].as_str().filter(|k| !matches!(*k, "left" | "right" | "middle" | "back" | "forward")).map(String::from)
                }).collect();
                let at: Vec<_> = args["steps"].as_array().into_iter().flatten().filter_map(|s| s["aim"]["what"].as_str()).collect();
                let at = if at.is_empty() { String::new() } else { format!(" At: {}.", at.join(", ")) };
                let typed = if typed.is_empty() { String::new() } else { format!(" Typed: {}.", typed.join(", ")) };
                (format!("{doing}.{at}{typed}"), format!("You did: {doing}"))
            }
            "note" => (format!("note {}", c.args), format!("You noted: {}", args["text"])),
            "wait" if args["for"] == "look" => {
                let what = args["window"].as_u64().map_or("the whole screen".into(), |id| format!("window {id}"));
                out.push((format!("You looked at {what}."), String::new()));
                continue
            }
            "wait" => (format!("wait {}", c.args), String::new()),
            name => (format!("{name} {}", c.args), format!("You did: {name}")),
        };
        // Done only means that the input was sent, and to the right thing if it was aimed. Whether it worked is in the next picture.
        let aimed = args["steps"].as_array().into_iter().flatten().any(|s| s["aim"].is_object());
        let result = match (c.name, &*c.result) {
            ("hand", "done") if aimed => "found and pressed",
            ("hand", "done") => "all keys were pressed",
            (_, result) => result,
        };
        out.push((format!("You did: {did} Result: {result}"), short));
    }
}

fn shrink(out: &mut Lines) {
    let cut = out.len().saturating_sub(20);
    for (full, short) in &mut out[..cut] { *full = short.clone() }
    out.retain(|(full, _)| !full.is_empty());
}

/// The user's words as the head reads them.
pub fn said_line(source: &str, text: &str, from: Option<&str>) -> String {
    if let Some(from) = from { return format!("The line {} asks you for the user: {}", json!(from), json!(text)) }
    format!("The user {}: {}", if source == "typed" { "typed to you" } else { "said" }, json!(text))
}

/// Tapes written before calls carried their state tell it by the first words of the result.
fn state_of_an_old_call(result: &str) -> &'static str {
    if result.starts_with("done") { "done" } else if result.starts_with("refused") || result.starts_with("error") { "failed" } else { "cancelled" }
}

/// The line under a note with the beginnings of words that bring it back.
const WHEN: &str = "  when: ";

fn folder() -> PathBuf {
    std::env::var_os("FLAMEWAKE_MEMORY").map(PathBuf::from).unwrap_or_else(|| data().join("memory"))
}

/// Byte ranges let edits leave everything outside a fact exactly as Atlas wrote it.
fn facts(content: &str) -> impl Iterator<Item = (&str, Option<&str>, std::ops::Range<usize>)> {
    let mut lines = content.split_inclusive('\n').peekable();
    let mut pos = 0;
    if let Some(first) = lines.next_if(|l| l.trim_end() == "---") {
        pos = first.len();
        for line in lines.by_ref() {
            pos += line.len();
            if line.trim_end() == "---" { break }
        }
    }
    std::iter::from_fn(move || loop {
        let start = pos;
        let raw = lines.next()?;
        pos += raw.len();
        let line = raw.trim_end_matches(['\r', '\n']);
        if line.trim().is_empty() || line.trim_start().starts_with('#') { continue }
        let when = lines.next_if(|l| l.starts_with(WHEN)).map(|l| {
            pos += l.len();
            l[WHEN.len()..].trim_end_matches(['\r', '\n'])
        });
        return Some((line, when, start..pos))
    })
}

fn edit(content: &mut String, old: &str, text: &str, when: Option<&str>) -> bool {
    let mut edits = vec![];
    for (line, words, range) in facts(content) {
        if line.strip_prefix("- ") != Some(old) { continue }
        let mut replacement = String::new();
        if !text.is_empty() {
            let newline = if content[range.clone()].ends_with("\r\n") { "\r\n" } else { "\n" };
            replacement = format!("- {text}{newline}");
            if let Some(w) = when.or(words) { replacement.push_str(&format!("{WHEN}{w}{newline}")) }
        }
        edits.push((range, replacement));
    }
    let found = !edits.is_empty();
    for (range, replacement) in edits.into_iter().rev() { content.replace_range(range, &replacement) }
    found
}

impl Tape {
    pub fn open(resume: bool) -> Self {
        let paths = files(&data().join("tape"), "jsonl");
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
        let last = paths.last().and_then(|p| p.file_stem()?.to_str()?.parse::<u64>().ok()).unwrap_or(0);
        let path = data().join(format!("tape/{}.jsonl", now.max(last + 1)));
        let mut tape = Self {
            file: OpenOptions::new().create(true).append(true).open(path).unwrap(),
            start: Instant::now(), lines: vec![], history: VecDeque::new(), recent: VecDeque::new(),
            memory: vec![],
        };
        if resume && std::env::var_os("FLAMEWAKE_MEMORY").is_some() && files(&folder(), "md").is_empty() {
            for old in files(&data().join("memory"), "md") {
                fs::copy(&old, folder().join(old.file_name().unwrap())).unwrap();
            }
        }
        tape.refresh();
        if !resume { tape.append("clear", json!({})) }
        // A run without a word leaves an empty journal: the talk is in an earlier one.
        if resume && let Some((n, talk)) = paths.iter().rev().map(|p| journal(p)).enumerate().find(|(_, j)| talked(j)) {
            for v in &talk {
                tape.remember(v);
                tape.relive(v);
            }
            // Only the short form: the pictures are gone and most of it is over.
            for (full, short) in &mut tape.lines { full.clone_from(short) }
            tape.lines.retain(|(full, _)| !full.is_empty());
            if !tape.lines.is_empty() {
                let line = "Flamewake was started again. Everything above is from before. Continue it only when the user asks.".to_string();
                tape.lines.push((line.clone(), line));
            }
            if n == 0 && talk.last().is_some_and(|v| v["kind"] != "end") {
                let mut actions: Vec<_> = tape.history.iter().rev().filter_map(|t| match t {
                    Tell::Act { text, .. } => Some(text.as_str()), _ => None,
                }).take(3).collect();
                actions.reverse();
                tape.event(&format!("The last session ended suddenly. The last things done were: {}. Do not repeat them on your own.", actions.join(", ")));
            }
        }
        tape
    }

    fn remember(&mut self, v: &Value) {
        let said = v["said"].as_u64().unwrap_or_default();
        let text = v["text"].as_str().unwrap_or_default();
        if v["kind"] == "user" {
            let kind = match v["source"].as_str() { Some("line") => "line", Some("typed") => "typed", Some("dictation") => "dictation", _ => "task" };
            self.history.push_back(Tell::Said { id: said, text: text.into(), kind, from: v["from"].as_str().map(String::from), at: v["at"].as_u64().unwrap_or_default() });
        } else if v["kind"] == "answer" {
            self.history.push_back(Tell::Answer { said, text: text.into() });
        } else if let Some(calls) = v["calls"].as_array() {
            for c in calls.iter().filter(|c| c["name"] == "hand" || c["name"] == "dictate") {
                let args: Value = serde_json::from_str(c["args"].as_str().unwrap()).unwrap();
                let result = c["result"].as_str().unwrap();
                let state = match c["state"].as_str() {
                    Some("done") => "done",
                    Some("failed") => "failed",
                    Some("cancelled") => "cancelled",
                    _ => state_of_an_old_call(result),
                };
                self.history.push_back(Tell::Act { said, id: format!("c{}_{}", v["version"], c["call"]),
                    text: args["doing"].as_str().unwrap_or_default().into(), state,
                    why: if state == "failed" { result.into() } else { String::new() } });
            }
        }
        while self.history.len() > 200 { self.history.pop_front(); }
    }

    /// An entry of the last journal as the head read it then.
    fn relive(&mut self, v: &Value) {
        let text = v["text"].as_str().unwrap_or_default();
        if v["kind"] == "event" { self.lines.push((text.into(), text.into())) }
        else if v["kind"] == "user" {
            let line = said_line(v["source"].as_str().unwrap_or_default(), text, v["from"].as_str());
            self.lines.push((line.clone(), line));
        } else if let Some(calls) = v["calls"].as_array() {
            let calls: Vec<_> = calls.iter().map(|c| Call { call: 0, state: "",
                name: ["hand", "dictate", "show", "wait", "note", "pass"].into_iter().find(|n| c["name"] == *n).unwrap_or("bad"),
                args: c["args"].as_str().unwrap_or("{}").into(), result: c["result"].as_str().unwrap_or_default().into() }).collect();
            told(&mut self.lines, text, &calls);
        }
    }

    pub fn replay(&self, room: &Room) {
        for item in &self.history { room.tell(item.clone()) }
    }
    fn append(&mut self, kind: &str, mut v: Value) {
        v["kind"] = kind.into();
        v["t"] = (self.start.elapsed().as_millis() as u64).into();
        self.remember(&v);
        self.file.write_all(format!("{v}\n").as_bytes()).unwrap();
    }

    pub fn end(&mut self) { self.append("end", json!({})) }
    pub fn event(&mut self, text: &str) {
        self.append("event", json!({"text":text}));
        self.lines.push((text.into(), text.into()));
    }
    pub fn words(&mut self, said: u64, at: u64, source: &'static str, text: &str, from: Option<&str>, room: &Room) {
        let mut entry = json!({"said":said,"at":at,"source":source,"text":text});
        if let Some(name) = from { entry["from"] = name.into() }
        self.append("user", entry);
        self.recent.push_back(text.into());
        if self.recent.len() > 4 { self.recent.pop_front(); }
        room.tell(Tell::Said { id: said, at, kind: source, text: text.into(), from: from.map(String::from) });
        let line = said_line(source, text, from);
        self.lines.push((line.clone(), line));
    }
    /// Something the user reads in the conversation, also after a restart.
    pub fn answer(&mut self, said: u64, text: &str, room: &Room) {
        self.append("answer", json!({"said":said,"text":text}));
        room.tell(Tell::Answer { said, text: text.into() });
    }
    pub fn turn(&mut self, version: u64, said: u64, text: &str, calls: &[Call]) {
        self.append("turn", json!({"version":version,"said":said,"text":text,"calls":calls}));
        told(&mut self.lines, text, calls);
    }
    pub fn so_far(&self) -> String { self.lines.iter().map(|(l, _)| format!("{l}\n")).collect() }
    pub fn shrink(&mut self) { shrink(&mut self.lines) }
    pub fn refresh(&mut self) -> bool {
        let mut changed = false;
        let mut previous = std::mem::take(&mut self.memory);
        for path in files(&folder(), "md") {
            let Ok((modified, len)) = fs::metadata(&path).and_then(|m| Ok((m.modified()?, m.len()))) else { continue };
            if let Some(i) = previous.iter().position(|(p, _, m, l)| (p, *m, *l) == (&path, modified, len)) {
                self.memory.push(previous.swap_remove(i));
            } else {
                // One broken file must not take the other notes away. It stays on the disk as it is.
                let content = match fs::read_to_string(&path) {
                    Ok(content) => content,
                    Err(e) => { eprintln!("Notes in {} cannot be read: {e}", path.display()); continue }
                };
                changed = true;
                self.memory.push((path, content, modified, len));
            }
        }
        changed || !previous.is_empty()
    }
    /// The notes that are always there. Those with `when` come by themselves, see `recall`.
    pub fn memory(&self) -> String {
        self.memory.iter().flat_map(|(_, s, ..)| facts(s)).filter(|f| f.1.is_none()).map(|f| f.0).collect::<Vec<_>>().join("\n")
    }
    /// Every note with its words.
    pub fn known(&self) -> String {
        self.memory.iter().flat_map(|(_, s, ..)| facts(s)).map(|(line, when, _)|
            when.map_or_else(|| line.to_string(), |w| format!("{line}\n{WHEN}{w}"))).collect::<Vec<_>>().join("\n")
    }
    /// Notes whose words were just said, or said a moment ago.
    pub fn recall(&self, words: &str) -> Vec<&str> {
        let said = self.recent.iter().map(String::as_str).chain([words]).collect::<Vec<_>>().join(" ").to_lowercase();
        let words: Vec<_> = said.split(|c: char| !c.is_alphanumeric()).collect();
        let heard = |t: &str| !t.is_empty() && if t.contains(' ') { said.contains(t) } else { words.iter().any(|w| w.starts_with(t)) };
        self.memory.iter().flat_map(|(_, s, ..)| facts(s))
            .filter(|f| f.1.is_some_and(|when| when.to_lowercase().split(',').any(|t| heard(t.trim()))))
            .map(|f| f.0).take(12).collect()
    }
    pub fn notes(&self, room: &Room) {
        room.tell(Tell::Notes { items: self.memory.iter().flat_map(|(_, s, ..)| facts(s)).filter_map(|f| f.0.strip_prefix("- ")).map(String::from).collect() });
    }
    /// `old` is changed in place and keeps its words unless there are new ones. An empty `text` removes it.
    pub fn note(&mut self, old: &str, text: &str, when: &[String], room: &Room) {
        let text = text.replace('\n', " ");
        let when = (!when.is_empty()).then(|| when.join(", ").replace('\n', " "));
        self.refresh();
        let mut found = false;
        if !old.is_empty() {
            for (path, content, ..) in &mut self.memory {
                if edit(content, old, &text, when.as_deref()) {
                    fs::write(path, content).unwrap();
                    found = true;
                }
            }
        }
        if !found && !text.is_empty() {
            let path = folder().join("notes.md");
            let sep = match self.memory.iter().find(|(p, ..)| *p == path) {
                Some((_, content, ..)) if !content.is_empty() && !content.ends_with('\n') => "\n",
                _ => "",
            };
            let mut file = OpenOptions::new().create(true).append(true).open(path).unwrap();
            writeln!(file, "{sep}- {text}").unwrap();
            if let Some(w) = when { writeln!(file, "{WHEN}{w}").unwrap() }
        }
        self.refresh();
        self.append("note", json!({"text":text,"replaces":old}));
        self.notes(room);
    }
}

#[test]
fn a_long_past_gets_short() {
    let mut out = vec![];
    let call = |name, args: &str| Call { call: 0, name, args: args.into(), result: "done".into(), state: "done" };
    for _ in 0..12 { told(&mut out, "task: write", &[call("hand", r#"{"seen":"empty page","doing":"write","steps":[{"move":[5,5]},{"down":"left"},{"up":"left"},{"text":"b"},{"down":"Enter"}]}"#), call("wait", r#"{"for":"look"}"#)]) }
    told(&mut out, "answer: ready", &[]);
    assert_eq!(out[0].0, "You saw: empty page");
    assert_eq!(out[1].0, "You did: write. Typed: \"b\", Enter. Result: all keys were pressed");
    shrink(&mut out);
    assert_eq!((&*out[0].0, &*out[1].0), ("You saw: empty page", "You did: write"));
    assert_eq!(out.last().unwrap().0, "You answered: ready");
}

#[test]
fn notes_come_back_by_their_words() {
    let mut tape = Tape { file: File::options().write(true).open("/dev/null").unwrap(), start: Instant::now(), lines: vec![],
        history: VecDeque::new(), recent: VecDeque::new(), memory: vec![(PathBuf::new(),
            "- Always here.\n- Mail: Gmail in Firefox.\n  when: почт, письм, inbox, e mail\n- Music: Spotify.\n  when: музык\n".into(), UNIX_EPOCH, 0)] };
    assert_eq!(tape.memory(), "- Always here.");
    assert_eq!(tape.recall("Открой почту, пожалуйста"), ["- Mail: Gmail in Firefox."]);
    assert!(tape.recall("подпочтовый").is_empty());
    tape.recent.push_back("Напиши письмо".into());
    assert_eq!(tape.recall("и включи музыку").len(), 2);
}

#[test]
fn atlas_metadata_and_headings_survive_an_edit() {
    let mut content = "---\r\ntags:\r\n- Old\r\n---\r\n# Home\r\n\r\n- Old\r\n  when: mail\r\n## More".to_string();
    assert!(edit(&mut content, "Old", "New", None));
    assert_eq!(content, "---\r\ntags:\r\n- Old\r\n---\r\n# Home\r\n\r\n- New\r\n  when: mail\r\n## More");
    assert_eq!(facts(&content).map(|(line, when, _)| (line, when)).collect::<Vec<_>>(), [("- New", Some("mail"))]);
}

#[test]
fn an_empty_run_is_no_talk() {
    assert!(!talked(&[json!({"kind":"event"}), json!({"kind":"end"})]));
    assert!(talked(&[json!({"kind":"user"})]) && talked(&[json!({"kind":"clear"}), json!({"kind":"end"})]));
}

#[test]
fn the_last_talk_comes_back() {
    let mut tape = Tape { file: File::options().write(true).open("/dev/null").unwrap(), start: Instant::now(), lines: vec![],
        history: VecDeque::new(), recent: VecDeque::new(), memory: vec![] };
    let call = Call { call: 0, name: "hand", args: r#"{"seen":"empty page","doing":"write","steps":[{"text":"b"}]}"#.into(), result: "done".into(), state: "done" };
    for v in [json!({"kind":"heard","source":"partial","text":"wri"}), json!({"kind":"user","source":"typed","text":"write b"}),
        json!({"kind":"turn","text":"task: write","calls":[call]}), json!({"kind":"turn","text":"answer: ready","calls":[]}),
        json!({"kind":"end"})] { tape.relive(&v) }
    assert_eq!(tape.lines.iter().map(|(_, short)| short.as_str()).collect::<Vec<_>>(),
        ["The user typed to you: \"write b\"", "You saw: empty page", "You did: write", "You answered: ready"]);
}

#[test]
fn a_call_keeps_its_state_and_old_tapes_still_read() {
    let mut tape = Tape { file: File::options().write(true).open("/dev/null").unwrap(), start: Instant::now(), lines: vec![],
        history: VecDeque::new(), recent: VecDeque::new(), memory: vec![] };
    let call = |result: &str, state| Call { call: 0, name: "hand", args: "{}".into(), result: result.into(), state };
    tape.remember(&json!({"calls":[call("any words", "failed")]}));
    for old in ["done", "refused at x", "error: y", "cancelled by the user", "stopped after 1 of 2 steps"] {
        tape.remember(&json!({"calls":[{"name":"hand","args":"{}","result":old}]}));
    }
    let states: Vec<_> = tape.history.iter().map(|t| match t { Tell::Act { state, .. } => *state, _ => "" }).collect();
    assert_eq!(states, ["failed", "done", "failed", "failed", "cancelled", "cancelled"]);
}

#[test]
fn one_broken_note_file_leaves_the_others() {
    let dir = std::env::temp_dir().join(format!("flamewake-notes-{:x}", rand::random::<u64>()));
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("a.md"), [b'-', b' ', 0xD0]).unwrap();
    fs::write(dir.join("b.md"), "- Good.\n").unwrap();
    // SAFETY: no other test reads or writes this variable.
    unsafe { std::env::set_var("FLAMEWAKE_MEMORY", &dir) };
    let mut tape = Tape { file: File::options().write(true).open("/dev/null").unwrap(), start: Instant::now(), lines: vec![],
        history: VecDeque::new(), recent: VecDeque::new(), memory: vec![] };
    assert!(tape.refresh());
    fs::remove_dir_all(dir).unwrap();
    assert_eq!(tape.memory(), "- Good.");
}
