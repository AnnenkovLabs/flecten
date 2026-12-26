//! Notices a model that repeats itself: a character, a piece of text, a word or a sentence.
//!
//! Lengths are UTF-16 units. Only the end of the text counts, so a check costs the same for a short
//! and for a long answer.

use crate::js::{head, is_space};

const WINDOW: usize = 4096;
const CHECK_STEP: usize = 24;
const MIN_LENGTH: usize = 32;
const MAX_CHAR_PERIOD: usize = 1024;
const MAX_WORDS: usize = 256;
const MAX_WORD_PERIOD: usize = 64;
const PREVIEW: usize = 60;
const NEWLINE: u16 = b'\n' as u16;
const PIPE: u16 = b'|' as u16;

/// What is repeated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepetitionKind {
    Character,
    Substring,
    Word,
    Sentence,
}

impl RepetitionKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Character => "character",
            Self::Substring => "substring",
            Self::Word => "word",
            Self::Sentence => "sentence",
        }
    }
}

/// A repetition at the end of a text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repetition {
    pub kind: RepetitionKind,
    pub unit: String,
    pub repeats: usize,
}

/// Which part of an answer repeats itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepetitionChannel {
    Output,
    Reasoning,
}

/// Units that look like a repetition are common in rules and tables, less so in prose.
enum UnitKind {
    Formatting,
    TableDivider,
    TableCell,
    Digits,
    Text,
}

fn is_blank(unit: u16) -> bool {
    matches!(unit, 9 | 10 | 13 | 32 | 160 | 0x2028 | 0x2029)
}

fn is_digit(unit: u16) -> bool {
    (48..=57).contains(&unit)
}

fn is_letter(unit: u16) -> bool {
    if let Ok(byte) = u8::try_from(unit)
        && byte.is_ascii()
    {
        return byte.is_ascii_alphabetic();
    }
    if matches!(
        unit,
        0x0590..=0x06ff | 0x0900..=0x0e7f | 0x3040..=0x30ff | 0x3400..=0x9fff | 0xac00..=0xd7af
    ) {
        return true;
    }
    char::from_u32(u32::from(unit)).is_some_and(|char| !char.to_lowercase().eq(char.to_uppercase()))
}

fn is_word_unit(unit: u16) -> bool {
    is_digit(unit) || (!is_blank(unit) && is_letter(unit))
}

fn is_divider_line(line: &[u16]) -> bool {
    let has = |sign: u8| line.contains(&u16::from(sign));
    let is_drawn = |unit: &u16| u8::try_from(*unit).is_ok_and(|byte| b"|-:+= \t".contains(&byte));
    line.iter().all(is_drawn) && (has(b'|') || has(b'+')) && (has(b'-') || has(b'='))
}

/// Whether every line that says something has a column of a table.
fn is_table(text: &[u16]) -> bool {
    let is_space = |unit: &u16| char::from_u32(u32::from(*unit)).is_some_and(is_space);
    let mut lines = text
        .split(|unit| *unit == NEWLINE)
        .filter(|line| !line.iter().all(is_space))
        .peekable();
    lines.peek().is_some() && lines.all(|line| line.contains(&PIPE))
}

fn last_line(window: &[u16]) -> &[u16] {
    let start = window.iter().rposition(|unit| *unit == NEWLINE);
    &window[start.map_or(0, |at| at + 1)..]
}

fn classify(unit: &[u16], window: &[u16]) -> UnitKind {
    let has_letter = unit.iter().any(|unit| !is_blank(*unit) && is_letter(*unit));
    let has_digit = unit.iter().any(|unit| is_digit(*unit));
    let in_one_line = !unit.contains(&NEWLINE);
    if !has_letter && !has_digit {
        return if in_one_line && is_divider_line(last_line(window)) {
            UnitKind::TableDivider
        } else {
            UnitKind::Formatting
        };
    }
    if in_one_line && unit.contains(&PIPE) && is_table(last_line(window)) {
        return UnitKind::TableCell;
    }
    if has_letter {
        UnitKind::Text
    } else {
        UnitKind::Digits
    }
}

fn is_loop(period: usize, repeats: usize, kind: &UnitKind) -> bool {
    let span = period * repeats;
    match kind {
        UnitKind::TableDivider => span >= 2048,
        UnitKind::TableCell => repeats >= 48 && span >= 512,
        UnitKind::Formatting => span >= 512,
        UnitKind::Digits => repeats >= 24 && span >= 96,
        UnitKind::Text => match period {
            1 => repeats >= 32,
            2..=3 => repeats >= 16 && span >= 36,
            4..=24 => repeats >= 10 && span >= 48,
            _ => repeats >= 6,
        },
    }
}

/// How often the last `period` items stand in a row at the end of `items`.
fn repeats_at_end<T: PartialEq>(items: &[T], period: usize) -> usize {
    let same = items
        .iter()
        .rev()
        .zip(items[..items.len() - period].iter().rev())
        .take_while(|(last, before)| last == before)
        .count();
    same / period + 1
}

fn repeated_text(window: &[u16]) -> Option<Repetition> {
    if window.len() < MIN_LENGTH {
        return None;
    }
    for period in 1..=MAX_CHAR_PERIOD.min(window.len() / 4) {
        let repeats = repeats_at_end(window, period);
        if repeats < 4 {
            continue;
        }
        let unit = &window[window.len() - period..];
        if !is_loop(period, repeats, &classify(unit, window)) {
            continue;
        }
        return Some(Repetition {
            kind: match period {
                1 => RepetitionKind::Character,
                2..=24 => RepetitionKind::Substring,
                _ => RepetitionKind::Sentence,
            },
            unit: String::from_utf16_lossy(unit),
            repeats,
        });
    }
    None
}

/// The last words of the window in lower case, each with its place.
fn last_words(window: &[u16]) -> (Vec<String>, Vec<usize>) {
    let (mut words, mut starts) = (Vec::new(), Vec::new());
    let mut end = window.len();
    while words.len() < MAX_WORDS {
        let Some(last) = window[..end].iter().rposition(|unit| is_word_unit(*unit)) else {
            break;
        };
        let before = window[..last].iter().rposition(|unit| !is_word_unit(*unit));
        let start = before.map_or(0, |at| at + 1);
        words.push(String::from_utf16_lossy(&window[start..=last]).to_lowercase());
        starts.push(start);
        end = start;
    }
    words.reverse();
    starts.reverse();
    (words, starts)
}

fn repeated_words(window: &[u16]) -> Option<Repetition> {
    let (words, starts) = last_words(window);
    if words.len() < 12 {
        return None;
    }
    for period in 1..=MAX_WORD_PERIOD.min(words.len() / 4) {
        let repeats = repeats_at_end(&words, period);
        if repeats < 6 {
            continue;
        }
        let start = starts[words.len() - period * repeats];
        let needed = match period {
            _ if is_table(&window[start..]) => 48,
            1 => 12,
            2..=4 => 8,
            _ => 6,
        };
        let unit = &words[words.len() - period..];
        let has_letter = unit.iter().any(|word| word.encode_utf16().any(is_letter));
        if repeats < needed || !has_letter {
            continue;
        }
        return Some(Repetition {
            kind: if period <= 2 {
                RepetitionKind::Word
            } else {
                RepetitionKind::Sentence
            },
            unit: unit.join(" "),
            repeats,
        });
    }
    None
}

fn detect(window: &[u16]) -> Option<Repetition> {
    repeated_text(window).or_else(|| repeated_words(window))
}

/// Whether the text ends in a loop.
pub fn detect_repetition(text: &str) -> Option<Repetition> {
    let units: Vec<u16> = text.encode_utf16().collect();
    detect(&units[units.len().saturating_sub(WINDOW)..])
}

/// One sentence about the loop, for the model and the user.
pub fn describe_repetition(found: &Repetition, channel: RepetitionChannel) -> String {
    let unit = found.unit.replace('\n', "\\n").replace('\r', "\\r");
    let channel = match channel {
        RepetitionChannel::Output => "output",
        RepetitionChannel::Reasoning => "reasoning",
    };
    format!(
        "Stopped {channel} repetition doom loop ({} \"{}\" repeated {} times).",
        found.kind.as_str(),
        head(&unit, PREVIEW),
        found.repeats
    )
}

/// Watches text that streams in, so that a loop can be stopped at once.
#[derive(Default)]
pub struct RepetitionGuard {
    tail: Vec<u16>,
    /// Units since the last check.
    pending: usize,
}

impl RepetitionGuard {
    /// Takes the next piece. After a loop was found the stream should end.
    pub fn push(&mut self, delta: &str) -> Option<Repetition> {
        let before = self.tail.len();
        self.tail.extend(delta.encode_utf16());
        self.pending += self.tail.len() - before;
        // Cut in bigger steps than a piece, so that not every piece moves the whole window.
        if self.tail.len() > 2 * WINDOW {
            self.tail.drain(..self.tail.len() - WINDOW);
        }
        if self.pending < CHECK_STEP {
            return None;
        }
        self.check()
    }

    /// Checks the end of a finished text.
    pub fn finish(&mut self) -> Option<Repetition> {
        self.check()
    }

    fn check(&mut self) -> Option<Repetition> {
        let window = &self.tail[self.tail.len().saturating_sub(WINDOW)..];
        if window.len() < MIN_LENGTH {
            return None;
        }
        self.pending = 0;
        detect(window)
    }
}
