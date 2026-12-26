//! The NUL-separated output of the git commands that the shadow repository reads.

use std::collections::HashMap;

const GITLINK_MODE: &str = "160000";
const SYMLINK_MODE: &str = "120000";
pub(crate) const EXECUTABLE_MODE: &str = "100755";

pub(crate) fn nul_list(output: &[u8]) -> Vec<String> {
    output
        .split(|byte| *byte == 0)
        .filter(|field| !field.is_empty())
        .map(|field| String::from_utf8_lossy(field).into_owned())
        .collect()
}

pub(crate) fn nul_input(paths: &[String]) -> Vec<u8> {
    let mut input = Vec::new();
    for path in paths {
        input.extend_from_slice(path.as_bytes());
        input.push(0);
    }
    input
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TreeChange {
    pub path: String,
    pub before_mode: String,
    pub after_mode: String,
    pub before_id: Option<String>,
    pub after_id: Option<String>,
}

impl TreeChange {
    pub fn is_special(&self) -> bool {
        [&self.before_mode, &self.after_mode]
            .iter()
            .any(|mode| *mode == SYMLINK_MODE || *mode == GITLINK_MODE)
    }

    pub fn ids(&self) -> impl Iterator<Item = &String> {
        self.before_id.iter().chain(&self.after_id)
    }
}

/// `git diff-tree -r -z --raw`: `:mode mode id id status\0path\0` for each file.
pub(crate) fn parse_raw_diff(output: &[u8]) -> Vec<TreeChange> {
    let id = |text: &str| text.bytes().any(|b| b != b'0').then(|| text.to_owned());
    nul_list(output)
        .as_chunks::<2>()
        .0
        .iter()
        .filter_map(|pair| {
            let meta: Vec<&str> = pair[0].strip_prefix(':')?.split(' ').collect();
            let [
                before_mode,
                after_mode,
                before,
                after,
                "A" | "D" | "M" | "T",
            ] = meta[..]
            else {
                return None;
            };
            Some(TreeChange {
                path: pair[1].clone(),
                before_mode: before_mode.to_owned(),
                after_mode: after_mode.to_owned(),
                before_id: id(before),
                after_id: id(after),
            })
        })
        .collect()
}

/// `git check-attr -z`: `path\0attribute\0value\0`; the paths with any of the attributes set.
pub(crate) fn attributed_paths(output: &[u8]) -> Vec<String> {
    let mut paths: Vec<String> = nul_list(output)
        .as_chunks::<3>()
        .0
        .iter()
        .filter(|field| field[2] != "unspecified" && field[2] != "unset")
        .map(|field| field[0].clone())
        .collect();
    paths.dedup();
    paths
}

/// `git cat-file --batch-check`: `id type size` lines; the sizes of the blobs.
pub(crate) fn parse_batch_check(output: &[u8]) -> HashMap<String, u64> {
    String::from_utf8_lossy(output)
        .lines()
        .filter_map(|line| {
            let mut fields = line.split(' ');
            let id = fields.next()?;
            (fields.next()? == "blob").then_some(())?;
            Some((id.to_owned(), fields.next()?.parse().ok()?))
        })
        .collect()
}

/// `git cat-file --batch`: `id type size\n<content>\n` for each object.
pub(crate) fn parse_batch(mut output: &[u8]) -> HashMap<&str, &[u8]> {
    let mut blobs = HashMap::new();
    while let Some(newline) = output.iter().position(|byte| *byte == b'\n') {
        let (header, rest) = output.split_at(newline);
        output = &rest[1..];
        let Ok(header) = std::str::from_utf8(header) else {
            break;
        };
        let mut fields = header.split(' ');
        let (Some(id), Some(kind), Some(size)) = (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        let Some(content) = size.parse().ok().and_then(|size: usize| output.get(..size)) else {
            break;
        };
        if kind == "blob" {
            blobs.insert(id, content);
        }
        output = output.get(content.len() + 1..).unwrap_or_default();
    }
    blobs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn git_output_parses() {
        let diff = b":100644 000000 aa 0000 D\0gone\0:000000 100755 00 bb A\0new\0";
        let changes = parse_raw_diff(diff);
        assert_eq!(changes[0].after_id, None);
        assert_eq!(changes[1].before_id, None);
        assert_eq!(changes[1].after_mode, EXECUTABLE_MODE);

        let blobs = parse_batch(b"aa blob 3\nx\ny\nbb missing\ncc blob 0\n\n");
        assert_eq!(blobs.len(), 2);
        assert_eq!(blobs["aa"], b"x\ny");
        assert_eq!(parse_batch_check(b"aa blob 7\nbb missing\n")["aa"], 7);
        let attributes = b"a\0text\0unspecified\0a\0eol\0lf\0b\0text\0unset\0";
        assert_eq!(attributed_paths(attributes), ["a"]);
    }
}
