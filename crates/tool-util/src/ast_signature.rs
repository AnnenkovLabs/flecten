//! The header of a definition as one short line.

use fl_base::utf16;

const MAX_SIGNATURE_UNITS: usize = 180;
const MAX_HEADER_UNITS: usize = 600;

/// The source from `from` up to the body, the arrow, the semicolon or, with `stop_at_equals`, the
/// value.
pub(crate) fn header_signature(
    source: &str,
    from: usize,
    to: usize,
    stop_at_equals: bool,
) -> String {
    let span = &source[from..to.max(from)];
    let span = utf16::head(span, MAX_HEADER_UNITS);
    let bytes = span.as_bytes();
    let (mut paren, mut angle, mut bracket) = (0u32, 0u32, 0u32);
    let mut end = bytes.len();
    for (index, &byte) in bytes.iter().enumerate() {
        match byte {
            b'(' => paren += 1,
            b')' => paren = paren.saturating_sub(1),
            b'<' => angle += 1,
            b'>' => angle = angle.saturating_sub(1),
            b'[' => bracket += 1,
            b']' => bracket = bracket.saturating_sub(1),
            _ if paren + angle + bracket > 0 => {}
            b'{' | b';' => {
                end = index;
                break;
            }
            b'=' => {
                let next = bytes.get(index + 1);
                if next == Some(&b'>') || (stop_at_equals && next != Some(&b'=')) {
                    end = index;
                    break;
                }
            }
            _ => {}
        }
    }
    let raw = &span[..end];
    let line = match raw.find('\n') {
        Some(newline) if !raw.contains('(') => &raw[..newline],
        _ => raw,
    };
    let collapsed: Vec<&str> = line
        .split([' ', '\t', '\n', '\r'])
        .filter(|word| !word.is_empty())
        .collect();
    let joined = collapsed.join(" ");
    if utf16::len(&joined) > MAX_SIGNATURE_UNITS {
        utf16::head(&joined, MAX_SIGNATURE_UNITS)
            .trim_end()
            .to_owned()
    } else {
        joined
    }
}
