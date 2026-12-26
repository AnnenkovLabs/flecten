//! When two spellings of a model id name the same model.

use fl_base::strings::{dash_slug, is_digits, trim};

/// Modifiers of derived checkpoints that metadata lookup may ignore.
const DERIVATIVE_MODIFIERS: [&str; 2] = ["uncensored", "abliterated"];

/// Trimmed, without a leading `~`, lowercase.
pub fn model_identity(id: &str) -> String {
    let id = trim(id);
    id.strip_prefix('~').unwrap_or(id).to_lowercase()
}

/// The last path segment of the identity, without derivative modifiers.
pub fn model_leaf(id: &str) -> String {
    let identity = model_identity(id);
    let mut leaf = identity.rsplit('/').next().unwrap_or_default().to_owned();
    for modifier in DERIVATIVE_MODIFIERS {
        leaf = leaf.replace(modifier, "");
    }
    leaf
}

/// Ignores namespace and separators but keeps the bounds between numbers: 4.1 is not 41.
pub fn base_identity(id: &str) -> String {
    let mut output = String::new();
    let (mut previous_number, mut gap) = (false, false);
    for char in model_leaf(id).chars() {
        let number = char.is_ascii_digit();
        if number || char.is_ascii_lowercase() {
            if number && previous_number && gap {
                output.push('.');
            }
            output.push(char);
            previous_number = number;
            gap = false;
        } else {
            gap = true;
        }
    }
    output
}

/// Product lines whose version may move around the tier name.
fn tiers(family: &str) -> Option<&'static [&'static str]> {
    Some(match family {
        "gemini" => &["flash", "pro"],
        "claude" => &["opus", "sonnet", "haiku", "fable", "mythos"],
        "gpt" => &[
            "mini", "nano", "pro", "codex", "astra", "sol", "luna", "terra",
        ],
        "qwen" => &["flash", "plus", "max", "coder"],
        "deepseek" => &["flash", "pro"],
        "glm" => &["flash", "air", "turbo"],
        "kimi" => &["code", "pro"],
        _ => return None,
    })
}

fn version_part(value: &str) -> bool {
    value.len() <= 2 && is_digits(value)
}

fn take<'a>(parts: &mut Vec<&'a str>) -> Option<&'a str> {
    (!parts.is_empty()).then(|| parts.remove(0))
}

/// One key for family-version-tier and family-tier-version; every trailing qualifier stays.
pub fn version_order_key(leaf: &str) -> Option<String> {
    // Routing punctuation and unknown characters are not interchangeable separators.
    let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || "-_. ".contains(c);
    if !leaf.chars().all(plain) {
        return None;
    }
    let slug = dash_slug(leaf);
    let mut parts: Vec<&str> = slug.split('-').collect();
    let head = take(&mut parts)?;
    // Qwen3.8 is also written Qwen-3.8. Digits are not merged across a separator.
    let family = head.trim_end_matches(|c: char| c.is_ascii_digit());
    let tiers = tiers(family)?;
    if family.len() < head.len() {
        parts.insert(0, &head[family.len()..]);
    }
    let tier_first = parts.first().is_some_and(|p| tiers.contains(p));
    let first_tier = if tier_first { take(&mut parts) } else { None };
    let lite = family == "gemini" && first_tier == Some("flash") && parts.first() == Some(&"lite");
    if lite {
        parts.remove(0);
    }
    let major = take(&mut parts).unwrap_or_default();
    let marker = match family {
        "deepseek" => "v",
        "kimi" => "k",
        _ => "",
    };
    if !version_part(major.strip_prefix(marker).unwrap_or(major)) {
        return None;
    }
    let minor = match parts.first() {
        Some(part) if version_part(part) => take(&mut parts).unwrap_or_default(),
        _ => "",
    };
    let tier = first_tier
        .or_else(|| take(&mut parts))
        .filter(|t| tiers.contains(t))?;
    if lite {
        parts.insert(0, "lite");
    }
    let mut key = vec![family, major, minor, tier];
    key.extend(parts);
    Some(key.join("/"))
}
