/// 32-bit FNV-1a over UTF-16 units, as seven base-36 digits.
fn short_hash(value: &str) -> String {
    let mut hash = value.encode_utf16().fold(2_166_136_261_u32, |hash, unit| {
        (hash ^ u32::from(unit)).wrapping_mul(16_777_619)
    });
    let mut digits = [b'0'; 7];
    for digit in digits.iter_mut().rev() {
        *digit = b"0123456789abcdefghijklmnopqrstuvwxyz"[(hash % 36) as usize];
        hash /= 36;
    }
    digits.iter().map(|&digit| char::from(digit)).collect()
}

fn hashed(name: &str, identity: &str) -> String {
    let head: String = name.chars().take(56).collect();
    format!("{head}_{}", short_hash(identity))
}

/// The name the model calls a tool of a server by, `mcp_<server>_<tool>`, at most 64 characters.
pub fn mcp_tool_name(server: &str, name: &str) -> String {
    let plain = |c: char| match c {
        'A'..='Z' | 'a'..='z' | '0'..='9' | '_' | '-' => c,
        _ => '_',
    };
    // One replacement per UTF-16 unit, so a name from a journal stays the same.
    let raw: String = format!("mcp_{server}_{name}")
        .chars()
        .flat_map(|c| std::iter::repeat_n(plain(c), c.len_utf16()))
        .collect();
    if raw.len() <= 64 {
        return raw;
    }
    hashed(&raw, &raw)
}

/// A name of its own for a tool whose usual name another one took, such as `a.b` next to `a_b`.
pub fn distinct_mcp_tool_name(taken: &str, server: &str, name: &str) -> String {
    hashed(taken, &format!("{server}/{name}"))
}
