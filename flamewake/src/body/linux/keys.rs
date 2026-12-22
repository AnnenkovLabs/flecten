//! DOM key names to evdev codes, US layout.

pub const SHIFT: u8 = 1;
pub const CONTROL: u8 = 4;
pub const ALT: u8 = 8;
pub const META: u8 = 64;

const NAMED: &[(&str, u16)] = &[
    ("Escape", 1), ("Backspace", 14), ("Tab", 15), ("Enter", 28), ("Space", 57), (" ", 57), ("CapsLock", 58),
    ("NumLock", 69), ("ScrollLock", 70), ("PrintScreen", 99), ("Pause", 119), ("ContextMenu", 127),
    ("Insert", 110), ("Delete", 111), ("Home", 102), ("End", 107), ("PageUp", 104), ("PageDown", 109),
    ("ArrowUp", 103), ("ArrowLeft", 105), ("ArrowRight", 106), ("ArrowDown", 108),
    ("Shift", 42), ("ShiftLeft", 42), ("ShiftRight", 54), ("Control", 29), ("ControlLeft", 29), ("ControlRight", 97),
    ("Alt", 56), ("AltLeft", 56), ("AltRight", 100), ("AltGraph", 100), ("Meta", 125), ("MetaLeft", 125), ("MetaRight", 126),
    ("AudioVolumeMute", 113), ("AudioVolumeDown", 114), ("AudioVolumeUp", 115), ("MediaTrackNext", 163),
    ("MediaPlayPause", 164), ("MediaTrackPrevious", 165), ("MediaStop", 166), ("BrightnessDown", 224), ("BrightnessUp", 225),
    ("`", 41), ("-", 12), ("=", 13), ("[", 26), ("]", 27), ("\\", 43), (";", 39), ("'", 40), (",", 51), (".", 52), ("/", 53),
];
/// evdev codes of the letters a to z.
const LETTERS: [u16; 26] = [30, 48, 46, 32, 18, 33, 34, 35, 23, 36, 37, 38, 50, 49, 24, 25, 16, 19, 31, 20, 22, 47, 17, 45, 21, 44];
/// evdev codes of the digits 1 to 9, then 0.
const DIGITS: [u16; 10] = [2, 3, 4, 5, 6, 7, 8, 9, 10, 11];

/// The evdev code of a DOM key name, `None` when the name is unknown.
pub fn code(name: &str) -> Option<u16> {
    if let Some((_, c)) = NAMED.iter().find(|(n, _)| *n == name) {
        return Some(*c);
    }
    let mut chars = name.chars();
    match (chars.next(), chars.next()) {
        (Some(c @ 'a'..='z'), None) | (Some(c @ 'A'..='Z'), None) => Some(LETTERS[c.to_ascii_lowercase() as usize - 'a' as usize]),
        (Some(c @ '0'..='9'), None) => Some(DIGITS[(c as usize + 9 - '0' as usize) % 10]),
        (Some('F'), _) => match name[1..].parse::<u16>().ok()? {
            n @ 1..=10 => Some(58 + n),
            11 => Some(87),
            12 => Some(88),
            n @ 13..=24 => Some(170 + n),
            _ => None,
        },
        _ => None,
    }
}

/// The bit in the chord mask when this code is a modifier.
pub fn modifier(code: u16) -> Option<u8> {
    match code {
        42 | 54 => Some(SHIFT),
        29 | 97 => Some(CONTROL),
        56 | 100 => Some(ALT),
        125 | 126 => Some(META),
        _ => None,
    }
}
