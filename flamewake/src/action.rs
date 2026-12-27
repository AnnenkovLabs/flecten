//! The six tools as types, and the parser that yields steps while their JSON is still arriving.

use jiter::{JsonValue as Json, PartialMode};
use serde::{Deserialize, Deserializer, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Step {
    /// The pointer goes to a named thing. The box is a first guess in thousandths of the latest picture, see `Hands::aim`.
    Aim { what: String, #[serde(rename = "box")] near: [i32; 4] },
    /// Thousandths of the latest picture, 0..=999.
    Move(i32, i32),
    /// Pixels.
    By(i32, i32),
    Down(String),
    Up(String),
    /// Notches: right, down.
    Wheel(i32, i32),
    /// Milliseconds.
    Wait(u32),
    /// Typed where the agent's keyboard is. Long texts arrive in pieces, each piece is its own step.
    Text(String),
    /// Countdown with this act before the next steps. The model writes `commit`, which is this, the press and its release.
    Confirm(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    /// A hand or dictate call starts. A dictation has no `doing`, its text goes where the user's keyboard is, see `Hands::home`.
    Open { call: usize, seen: String, doing: String, dictate: bool },
    Step(Step),
    Close { call: usize },
    Show(Show),
    Wait(Wait),
    Note(Note),
    Pass(Pass),
    /// Only while getting to know the user.
    Bash { call: usize, doing: String, command: String },
    Bad { call: usize, why: String },
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Show {
    #[serde(skip)] pub call: usize,
    pub id: String,
    pub kind: ShowKind,
    #[serde(default, deserialize_with = "nullable")] pub points: Vec<(i32, i32)>,
    #[serde(default, deserialize_with = "nullable")] pub text: String,
    #[serde(default, deserialize_with = "nullable")] pub seconds: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShowKind { Text, Box, Circle, Arrow, Line, Erase }

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Wait {
    #[serde(skip)] pub call: usize,
    #[serde(rename = "for")]
    pub what: WaitFor,
    pub window: Option<u64>,
    /// left, top, right, bottom in thousandths.
    pub area: Option<[i32; 4]>,
    pub seconds: Option<u32>,
    #[serde(default, deserialize_with = "nullable")] pub question: String,
    /// What the picture before this one showed.
    #[serde(default, deserialize_with = "nullable")] pub seen: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WaitFor { Look, Still, Change, Time, Thought }

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Note {
    #[serde(skip)] pub call: usize,
    pub text: String,
    pub replaces: Option<String>,
    /// Beginnings of words that bring the note back. Empty: it is always there.
    #[serde(default, deserialize_with = "nullable")] pub when: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Pass {
    #[serde(skip)] pub call: usize,
    pub to: String,
    pub text: String,
}

#[derive(Deserialize)]
struct Bash { doing: String, command: String }

/// The model writes `null` for a field it leaves out.
fn nullable<'de, D: Deserializer<'de>, T: Default + Deserialize<'de>>(d: D) -> Result<T, D::Error> {
    Option::deserialize(d).map(Option::unwrap_or_default)
}

fn arguments<'a, T: Deserialize<'a>>(args: &'a str) -> Result<T, String> {
    // The first line: serde's message. The lines below are a drawing with a caret.
    sonic_rs::from_str(args).map_err(|e| format!("{BAD}: {}", e.to_string().lines().next().unwrap_or_default()))
}

const BAD: &str = "invalid tool arguments";

/// One per model answer.
pub struct Parser {
    calls: Vec<Call>,
    next: usize,
}

#[derive(Default)]
struct Call {
    name: String,
    args: String,
    open: bool,
    /// Steps that are out, and bytes of the text that is still arriving.
    sent: usize,
    typed: usize,
    /// Steps of a call that cannot be undone wait here until the press that does it is named.
    held: Vec<Part>,
    committed: bool,
}

impl Parser {
    pub fn new() -> Self {
        Self { calls: Vec::new(), next: 0 }
    }

    /// A streamed piece of one tool call. `name` comes once, with the first piece of the call.
    pub fn feed(&mut self, call: usize, name: Option<&str>, args: &str) -> Vec<Part> {
        if call < self.next { return vec![] }
        if call >= self.calls.len() { self.calls.resize_with(call + 1, Call::default) }
        let state = &mut self.calls[call];
        if let Some(name) = name { state.name = name.into() }
        state.args.push_str(args);
        if call == self.next { self.drain(false) } else { vec![] }
    }

    /// The answer is over.
    pub fn finish(&mut self) -> Vec<Part> {
        self.drain(true)
    }

    fn drain(&mut self, finish: bool) -> Vec<Part> {
        let mut out = Vec::new();
        while let Some(state) = self.calls.get_mut(self.next) {
            let call = self.next;
            match state.emit(call, &mut out) {
                Ok(false) if !finish => break,
                Ok(false) => {
                    if state.open { out.push(Part::Close { call }) }
                    out.push(Part::Bad { call, why: "the answer was cut off".into() });
                }
                Err(why) => out.push(Part::Bad { call, why }),
                Ok(true) => {}
            }
            self.next += 1;
        }
        out
    }
}

/// Only for what is harmless a little off: drawings, the area to look at, the guess of an aim.
fn coord(n: i32) -> i32 { n.clamp(0, 999) }

/// The longest pause between two steps. What takes longer is for the wait tool, which holds nothing up.
const LONGEST_WAIT: i64 = 60_000;

/// Why a step cannot be done, for the model.
fn parse_step(step: &Json) -> Result<Step, &'static str> {
    const WRONG: &str = "invalid step";
    let Json::Object(obj) = step else { return Err(WRONG) };
    let [(key, value)] = obj.as_slice() else { return Err(WRONG) };
    Ok(match (key.as_ref(), value) {
        ("down", Json::Str(s)) => Step::Down(s.to_string()),
        ("up", Json::Str(s)) => Step::Up(s.to_string()),
        ("aim", Json::Object(aim)) => {
            let get = |name: &str| aim.iter().find(|(k, _)| k == name).map(|(_, v)| v);
            let (Some(Json::Str(what)), Some(Json::Array(near))) = (get("what"), get("box")) else { return Err(WRONG) };
            let near: Vec<i32> = near.iter().filter_map(|n| match n { Json::Int(n) => Some((*n).clamp(0, 999) as i32), _ => None }).collect();
            Step::Aim { what: what.to_string(), near: near.try_into().map_err(|_| WRONG)? }
        }
        ("wait", Json::Int(n)) if *n > LONGEST_WAIT => return Err("invalid step: a wait between steps is at most 60000 ms, for longer use the wait tool"),
        ("wait", Json::Int(n)) => Step::Wait((*n).try_into().map_err(|_| WRONG)?),
        (key, Json::Array(pair)) => {
            let [Json::Int(x), Json::Int(y)] = pair.as_slice() else { return Err(WRONG) };
            let int = |n: i64| i32::try_from(n).map_err(|_| WRONG);
            match key {
                // Moved to the edge instead, the press after it would hit whatever stands there.
                "move" if !(0..1000).contains(x) || !(0..1000).contains(y) => return Err("invalid step: move takes coordinates from 0 to 999"),
                "move" => Step::Move(int(*x)?, int(*y)?),
                "by" => Step::By(int(*x)?, int(*y)?),
                "wheel" => Step::Wheel(int(*x)?, int(*y)?),
                _ => return Err(WRONG),
            }
        }
        _ => return Err(WRONG),
    })
}

impl Call {
    fn emit(&mut self, call: usize, out: &mut Vec<Part>) -> Result<bool, String> {
        let (mut depth, mut quoted, mut escape, mut value) = (0, false, false, false);
        for b in self.args.bytes() {
            match b {
                _ if escape => escape = false,
                b'\\' if quoted => escape = true,
                b'"' => quoted = !quoted,
                _ if quoted => {}
                b'{' => depth += 1,
                b'}' => depth -= 1,
                b':' | b',' => value = b == b':',
                _ => {}
            }
        }
        let done = depth == 0 && self.args.trim_end().ends_with('}');
        if !matches!(self.name.as_str(), "hand" | "dictate") {
            if !done { return Ok(false) }
            out.push(match self.name.as_str() {
                "show" => {
                    let mut show: Show = arguments(&self.args)?;
                    show.call = call;
                    for (x, y) in &mut show.points { (*x, *y) = (coord(*x), coord(*y)) }
                    Part::Show(show)
                }
                "wait" => {
                    let mut wait: Wait = arguments(&self.args)?;
                    wait.call = call;
                    wait.area = wait.area.map(|a| a.map(coord));
                    Part::Wait(wait)
                }
                "pass" => Part::Pass(Pass { call, ..arguments(&self.args)? }),
                "note" => Part::Note(Note { call, ..arguments(&self.args)? }),
                "bash" => {
                    let b: Bash = arguments(&self.args)?;
                    Part::Bash { call, doing: b.doing, command: b.command }
                }
                _ => return Err("unknown tool".into()),
            });
            return Ok(true)
        }

        let parsed = Json::parse_with_config(self.args.as_bytes(), false, PartialMode::TrailingStrings);
        let Ok(Json::Object(fields)) = parsed else { return if done { Err(BAD.into()) } else { Ok(false) } };
        let index = |key: &str| fields.iter().position(|(k, _)| k == key).unwrap_or(fields.len());
        let string = |i: usize| match fields.get(i) {
            Some((_, Json::Str(s))) if !(quoted && value && i + 1 == fields.len()) => Some(s.as_ref()),
            _ => None,
        };
        if self.name == "dictate" {
            if !self.open {
                out.push(Part::Open { call, seen: String::new(), doing: String::new(), dictate: true });
                self.open = true;
            }
            match fields.get(index("text")) {
                Some((_, Json::Str(text))) => stream(text, &mut self.typed, out),
                _ if done => return Err(BAD.into()),
                _ => {}
            }
        } else {
            let steps = match fields.get(index("steps")) {
                Some((_, Json::Array(steps))) => steps.as_slice(),
                _ if done => return Err(BAD.into()),
                _ => return Ok(false),
            };
            if !self.open {
                let text = |key| string(index(key)).unwrap_or_default().to_string();
                out.push(Part::Open { call, seen: text("seen"), doing: text("doing"), dictate: false });
                self.open = true;
            }
            let lost = string(index("irreversible"));
            let mut new = vec![];
            for (i, step) in steps.iter().enumerate().skip(self.sent) {
                let whole = i + 1 < steps.len() || depth < 2;
                match step {
                    Json::Object(field) if matches!(field.as_slice(), [(key, Json::Str(_))] if key == "text") => {
                        let Json::Str(text) = &field[0].1 else { return Err(BAD.into()) };
                        stream(text, &mut self.typed, &mut new);
                    }
                    _ if !whole => break,
                    Json::Object(field) if matches!(field.as_slice(), [(key, Json::Str(_))] if key == "commit") => {
                        let Json::Str(press) = &field[0].1 else { return Err(BAD.into()) };
                        let act = lost.filter(|l| !l.is_empty()).or_else(|| string(index("doing"))).unwrap_or_default();
                        new.extend([Step::Confirm(act.into()), Step::Down(press.to_string()), Step::Up(press.to_string())].map(Part::Step));
                        self.committed = true;
                    }
                    _ => new.push(Part::Step(parse_step(step)?)),
                }
                if !whole { break }
                self.sent += 1;
                self.typed = 0;
            }
            self.held.append(&mut new);
            // The model named what is lost for good but not the press that does it: nobody else can know which one it is.
            if done && lost.is_some_and(|l| !l.is_empty()) && !self.committed {
                return Err("nothing was done: irreversible names an act, but no step is commit. Use commit for the press that does it, or leave irreversible empty".into())
            }
            if lost == Some("") || self.committed || done { out.append(&mut self.held) }
        }
        if done { out.push(Part::Close { call }) }
        Ok(done)
    }
}

/// Yields what is new in a text that is still arriving.
/// TrailingStrings leaves out unfinished escapes, including half of a surrogate pair.
/// Every line break comes out as one `\n`: a system that presses Enter for `\r` too would send a form twice.
fn stream(text: &str, typed: &mut usize, out: &mut Vec<Part>) {
    if text.len() <= *typed { return }
    let mut new = &text[*typed..];
    // The `\r` of this break was the end of the piece before.
    if text[..*typed].ends_with('\r') { new = new.strip_prefix('\n').unwrap_or(new) }
    *typed = text.len();
    if !new.is_empty() { out.push(Part::Step(Step::Text(new.replace("\r\n", "\n").replace('\r', "\n")))) }
}

#[test]
fn streamed_answer() {
    let answer = [
        ("hand", r#"{"seen":"Поле пустое","doing":"Пишу","irreversible":"Отправить","steps":[{"aim":{"what":"поле","box":[400,100,442,1108]}},{"down":"left"},{"text":"Прив\u0435т"},{"commit":"Enter"}]}"#),
        ("dictate", r#"{"text":"Прив\u0435т, \"мир\"! \\ \uD83D\uDE03\n"}"#),
        ("show", r#"{"id":"a","kind":"box","points":[[1,2],[3,4]]}"#),
        ("wait", r#"{"for":"look"}"#),
        ("note", r#"{"text":"Готово"}"#),
    ];
    for width in [usize::MAX, 1, 7] {
        let mut parser = Parser::new();
        let mut parts = Vec::new();
        for (call, (tool, mut args)) in answer.into_iter().enumerate() {
            let mut name = Some(tool);
            while !args.is_empty() {
                let end = args.char_indices().nth(width).map_or(args.len(), |(i, _)| i);
                parts.extend(parser.feed(call, name.take(), &args[..end]));
                args = &args[end..];
            }
        }
        parts.extend(parser.finish());
        let mut whole: Vec<Part> = Vec::new();
        for part in parts {
            match (whole.last_mut(), part) {
                (Some(Part::Step(Step::Text(a))), Part::Step(Step::Text(b))) => a.push_str(&b),
                (_, part) => whole.push(part),
            }
        }
        let step = |s| Part::Step(s);
        assert_eq!(whole[..10], [Part::Open { call: 0, seen: "Поле пустое".into(), doing: "Пишу".into(), dictate: false }, step(Step::Aim { what: "поле".into(), near: [400, 100, 442, 999] }),
            step(Step::Down("left".into())), step(Step::Text("Привет".into())), step(Step::Confirm("Отправить".into())),
            step(Step::Down("Enter".into())), step(Step::Up("Enter".into())), Part::Close { call: 0 },
            Part::Open { call: 1, seen: "".into(), doing: "".into(), dictate: true },
            step(Step::Text("Привет, \"мир\"! \\ 😃\n".into()))], "{width}");
        assert!(matches!(whole[10..], [Part::Close { .. }, Part::Show(_), Part::Wait(_), Part::Note(_)]), "{width}");
        // Every press the model did not mark stays undone when it says that something is lost for good.
        let args = r#"{"seen":"","doing":"Отправляю","irreversible":"Ок в чат","steps":[{"text":"Ок"},{"down":"Enter"}]}"#;
        let mut parser = Parser::new();
        let mut parts = vec![];
        for c in args.chars() { parts.extend(parser.feed(0, parts.is_empty().then_some("hand"), &c.to_string())) }
        assert!(matches!(parts[..], [Part::Open { .. }, Part::Bad { call: 0, .. }]), "{parts:?}");
    }
}

#[test]
fn null_is_absent_and_a_wrong_field_is_named() {
    let feed = |tool, args| Parser::new().feed(0, Some(tool), args);
    assert!(matches!(&feed("show", r#"{"id":"a","kind":"erase","points":null,"text":null,"seconds":null}"#)[..],
        [Part::Show(s)] if s.points.is_empty() && s.text.is_empty() && s.seconds == 0));
    assert!(matches!(&feed("note", r#"{"text":"a","replaces":null,"when":null}"#)[..], [Part::Note(n)] if n.when.is_empty()));
    for (args, names) in [(r#"{"id":"a"}"#, "missing field `kind`"), (r#"{"id":"a","kind":"box","seconds":"five"}"#, "expected u32")] {
        let wrong = feed("show", args);
        assert!(matches!(&wrong[..], [Part::Bad { why, .. }] if why.starts_with(BAD) && why.contains(names) && !why.contains('\n')), "{wrong:?}");
    }
}

#[test]
fn a_line_break_is_one_and_a_step_out_of_range_is_refused() {
    let text = r#"{"text":"a\r\nb\rc\n\r\n"}"#;
    for width in [1, 3, text.len()] {
        let mut parser = Parser::new();
        let mut typed = String::new();
        for (i, piece) in text.as_bytes().chunks(width).enumerate() {
            for part in parser.feed(0, (i == 0).then_some("dictate"), std::str::from_utf8(piece).unwrap()) {
                if let Part::Step(Step::Text(t)) = part { typed.push_str(&t) }
            }
        }
        assert_eq!(typed, "a\nb\nc\n\n", "{width}");
    }
    for (step, names) in [(r#"{"move":[1500,500]}"#, "0 to 999"), (r#"{"move":[5,-1]}"#, "0 to 999"), (r#"{"wait":60001}"#, "at most 60000")] {
        let args = format!(r#"{{"seen":"","doing":"","irreversible":"","steps":[{step},{{"down":"left"}}]}}"#);
        let parts = Parser::new().feed(0, Some("hand"), &args);
        assert!(matches!(&parts[..], [Part::Open { .. }, Part::Bad { why, .. }] if why.contains(names)), "{parts:?}");
    }
}
