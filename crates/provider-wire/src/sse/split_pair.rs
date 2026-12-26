//! Characters that a provider cut in two. Some count text in UTF-16 units, so one event can end
//! with the first half of an emoji (`\ud83d`) and the next one start with the second (`\ude00`).

use std::ops::Range;

const FIRST: Range<u32> = 0xd800..0xdc00;
const SECOND: Range<u32> = 0xdc00..0xe000;
/// The length of `\uXXXX`.
const ESCAPE: usize = 6;

/// The first half that ended the text of an earlier event, still escaped.
#[derive(Default)]
pub(super) struct SplitPair(Option<String>);

impl SplitPair {
    /// The JSON of an event with a first half held back until the event that has the second.
    pub fn join(&mut self, mut data: String) -> String {
        let second = halves(&data, SECOND).find(|at| starts_text(&data, *at));
        if let (Some(at), Some(first)) = (second, &self.0) {
            data.insert_str(at, first);
            self.0 = None;
        }
        let first = halves(&data, FIRST).find(|at| ends_text(&data, *at));
        if let Some(at) = first {
            self.0 = Some(data.drain(at..at + ESCAPE).collect());
        }
        data
    }
}

fn starts_text(data: &str, at: usize) -> bool {
    let before = &data[..at];
    before.ends_with('"') && !before.ends_with("\\\"")
}

fn ends_text(data: &str, at: usize) -> bool {
    let slashes = data[..at].bytes().rev().take_while(|byte| *byte == b'\\');
    slashes.count() % 2 == 0 && data[at + ESCAPE..].starts_with('"')
}

/// Where an escape for a unit in `range` starts.
fn halves(data: &str, range: Range<u32>) -> impl Iterator<Item = usize> {
    data.match_indices("\\u").filter_map(move |(at, _)| {
        let digits = data.get(at + 2..at + ESCAPE)?;
        let unit = u32::from_str_radix(digits, 16).ok()?;
        range.contains(&unit).then_some(at)
    })
}
