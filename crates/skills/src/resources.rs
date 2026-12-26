//! The files a skill brings along, read as text on demand.

use std::path::Path;

use fl_base::fs::{EntryKind, read_dir_sorted, read_start};
use fl_base::paths::canonical_existing_path;
use fl_base::{BoxFuture, Error, Result, task};

use crate::builtin;
use crate::schema::{MAX_SKILL_BYTES, Skill, SkillSource};

/// The most resources a skill lists.
pub const MAX_SKILL_RESOURCES: usize = 200;
const MAX_DEPTH: usize = 4;
const UNLISTED: &str = "Resource is not listed in this skill.";

/// The text of a resource of a skill.
#[derive(Debug, Clone, PartialEq)]
pub struct SkillResource {
    pub name: String,
    pub path: String,
    pub text: String,
    pub truncated: bool,
}

/// The files below `directory`, without the `SKILL.md` of its root. Symbolic links are left out.
pub fn list_skill_resources(directory: &Path, limit: usize) -> Vec<String> {
    fn walk(current: &Path, prefix: &str, depth: usize, limit: usize, found: &mut Vec<String>) {
        if depth > MAX_DEPTH || found.len() >= limit {
            return;
        }
        for entry in read_dir_sorted(current).unwrap_or_default() {
            if found.len() >= limit {
                return;
            }
            if entry.name == ".git" || entry.name == "node_modules" {
                continue;
            }
            let relative = format!("{prefix}{}", entry.name);
            match entry.kind {
                EntryKind::Dir => walk(
                    &current.join(&entry.name),
                    &format!("{relative}/"),
                    depth + 1,
                    limit,
                    found,
                ),
                EntryKind::File if relative != "SKILL.md" => found.push(relative),
                _ => {}
            }
        }
    }
    let mut found = Vec::new();
    walk(directory, "", 0, limit, &mut found);
    found
}

/// The resources of a skill, bundled ones included.
pub fn list_skill_resources_for(skill: &Skill, limit: usize) -> Vec<String> {
    if skill.source == SkillSource::Builtin {
        let bundled = builtin::resources(&skill.name).iter();
        return bundled
            .take(limit)
            .map(|(path, _)| (*path).to_owned())
            .collect();
    }
    list_skill_resources(Path::new(&skill.directory), limit)
}

fn read(skill: &Skill, path: &str) -> Result<SkillResource> {
    let resource = |text, truncated| SkillResource {
        name: skill.name.clone(),
        path: path.to_owned(),
        text,
        truncated,
    };
    if skill.source == SkillSource::Builtin {
        let bundled = builtin::resources(&skill.name);
        let found = bundled.iter().find(|(listed, _)| *listed == path);
        let (_, text) = found.ok_or_else(|| Error::invalid(UNLISTED))?;
        return Ok(resource(text().into_owned(), false));
    }
    let directory = Path::new(&skill.directory);
    let listed = list_skill_resources(directory, MAX_SKILL_RESOURCES);
    if !listed.iter().any(|listed| listed == path) {
        return Err(Error::invalid(UNLISTED));
    }
    let root = canonical_existing_path(directory)?;
    let target = canonical_existing_path(&directory.join(path))?;
    if !target.starts_with(&root) {
        return Err(Error::invalid(
            "Resource path resolves outside the skill directory.",
        ));
    }
    if !target.metadata()?.is_file() {
        return Err(Error::invalid("Skill resource must be a regular file."));
    }
    let (mut bytes, truncated) = read_start(&target, MAX_SKILL_BYTES)?;
    if bytes.contains(&0) {
        return Err(Error::invalid(
            "Binary skill resource cannot be opened as text.",
        ));
    }
    // The limit can fall inside a character; that last one is left out.
    if truncated
        && let Err(error) = std::str::from_utf8(&bytes)
        && error.error_len().is_none()
    {
        bytes.truncate(error.valid_up_to());
    }
    let text = String::from_utf8(bytes)
        .map_err(|_| Error::invalid("The resource is not valid UTF-8 text."))?;
    let text = text
        .strip_prefix('\u{feff}')
        .map(str::to_owned)
        .unwrap_or(text);
    Ok(resource(text, truncated))
}

/// Shows a listed resource as text; it is never run or taken as instructions.
pub fn read_skill_resource(skill: &Skill, path: &str) -> BoxFuture<'static, Result<SkillResource>> {
    let (skill, path) = (skill.clone(), path.to_owned());
    task::blocking("skill resource", Box::new(move || read(&skill, &path)))
}
