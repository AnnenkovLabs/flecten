//! Byte tables and code point classes.

// Byte classification tags for single-pass ASCII scanning.
pub(super) const K_OTHER: u8 = 0;
pub(super) const K_NEWLINE: u8 = 1;
pub(super) const K_WS: u8 = 2;
pub(super) const K_DIGIT: u8 = 3;
pub(super) const K_UPPER: u8 = 4;
pub(super) const K_LOWER: u8 = 5;
pub(super) const K_B64_PUNCT: u8 = 6; // '+', '/', '='
pub(super) const K_PUNCT: u8 = 7;

// Mode-detection bitflags per ASCII byte.
pub(super) const F_STRUCTURAL: u8 = 1;
pub(super) const F_CODE_PUNCT: u8 = 2;

pub(super) const ASCII_KIND: [u8; 128] = {
    let mut table = [K_OTHER; 128];
    let mut c = 0usize;
    while c < 128 {
        table[c] = if c == 10 {
            K_NEWLINE
        } else if c == 32 || c == 9 || c == 11 || c == 12 || c == 13 {
            K_WS
        } else if c >= 48 && c <= 57 {
            K_DIGIT
        } else if c >= 65 && c <= 90 {
            K_UPPER
        } else if c >= 97 && c <= 122 {
            K_LOWER
        } else if c == 43 || c == 47 || c == 61 {
            K_B64_PUNCT
        } else if (c >= 33 && c <= 47)
            || (c >= 58 && c <= 64)
            || (c >= 91 && c <= 96)
            || (c >= 123 && c <= 126)
        {
            K_PUNCT
        } else {
            K_OTHER
        };
        c += 1;
    }
    table
};

pub(super) const ASCII_MODE_FLAGS: [u8; 128] = {
    let mut table = [0u8; 128];
    let mut c = 0usize;
    while c < 128 {
        let b = c as u8;
        let s = matches!(b, b'{' | b'}' | b'[' | b']' | b'"' | b':' | b',');
        let p = matches!(
            b,
            b';' | b'='
                | b'('
                | b')'
                | b'<'
                | b'>'
                | b'#'
                | b'/'
                | b'*'
                | b'+'
                | b'-'
                | b'_'
                | b'&'
                | b'|'
                | b'!'
                | b'?'
                | b'.'
                | b'\\'
                | b':'
        );
        table[c] = (if s { F_STRUCTURAL } else { 0 }) | (if p { F_CODE_PUNCT } else { 0 });
        c += 1;
    }
    table
};

#[inline]
pub(super) fn is_whitespace(code: u32) -> bool {
    matches!(
        code,
        32 | 9 | 11 | 12 | 13 | 0x00A0 | 0x1680 | 0x2000
            ..=0x200A | 0x2028 | 0x2029 | 0x202F | 0x205F | 0x3000
    )
}

#[inline]
pub(super) fn is_cyrillic(code: u32) -> bool {
    (0x0400..=0x052F).contains(&code)
        || (0x1C80..=0x1C8F).contains(&code)
        || (0x2DE0..=0x2DFF).contains(&code)
        || (0xA640..=0xA69F).contains(&code)
}

#[inline]
pub(super) fn is_cjk(code: u32) -> bool {
    (0x1100..=0x11FF).contains(&code)
        || (0x2E80..=0x2FFF).contains(&code)
        || (0x3040..=0x30FF).contains(&code)
        || (0x3400..=0x4DBF).contains(&code)
        || (0x4E00..=0x9FFF).contains(&code)
        || (0xAC00..=0xD7AF).contains(&code)
        || (0xF900..=0xFAFF).contains(&code)
        || (0x20000..=0x3FFFF).contains(&code)
}

#[inline]
pub(super) fn is_emoji(code: u32) -> bool {
    (0x1F000..=0x1F2FF).contains(&code)
        || (0x1F300..=0x1FAFF).contains(&code)
        || (0x2600..=0x27BF).contains(&code)
        || (0x2B00..=0x2BFF).contains(&code)
}

#[inline]
pub(super) fn is_emoji_joiner(code: u32) -> bool {
    code == 0xFE0F || code == 0x200D || code == 0x20E3 || (0x1F3FB..=0x1F3FF).contains(&code)
}
