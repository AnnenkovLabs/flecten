//! Models of other vendors that chat endpoints host, by how they take a reasoning level.

use super::has_any;
use crate::model_family::{after_each, leading_number};

/// The major and minor version after `prefix`, as in `qwen3.8`, `glm-5-2` or `glm-5p2`. The size in
/// `qwen3-32b` is not a version.
pub(super) fn version_after(id: &str, prefix: &str) -> Option<(u64, u64)> {
    after_each(id, prefix).find_map(|(_, rest)| {
        let rest = rest.strip_prefix(['-', '.']).unwrap_or(rest);
        let (major, rest) = leading_number(rest)?;
        let minor = rest
            .strip_prefix(['.', '-', 'p'])
            .and_then(leading_number)
            .filter(|(_, rest)| !rest.starts_with('b'));
        Some((major, minor.map_or(0, |(minor, _)| minor)))
    })
}

pub(super) fn is_deepseek_with_levels(id: &str) -> bool {
    has_any(id, &["deepseek-v4", "deepseek-flash", "deepseek-pro"])
}

pub(super) fn is_alibaba_with_levels(id: &str) -> bool {
    version_after(id, "qwen") >= Some((3, 8))
        || is_deepseek_with_levels(id)
        || version_after(id, "glm") >= Some((5, 2))
}

/// Models of Alibaba that think whatever the request says.
pub(super) fn is_fixed_alibaba(id: &str) -> bool {
    has_any(
        id,
        &[
            "-thinking",
            "qwq",
            "deepseek-r1",
            "minimax-m2",
            "minimax.m2",
        ],
    )
}

pub(super) fn is_alibaba_with_budget(id: &str) -> bool {
    !is_fixed_alibaba(id)
        && !is_alibaba_with_levels(id)
        && has_any(id, &["qwen3", "qwen-plus", "qwen-flash", "qwen-turbo"])
}
