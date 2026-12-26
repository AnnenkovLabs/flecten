//! The skills that ship with the app.

use std::path::PathBuf;

use fl_base::{paths, prompt};
use fl_proto::skills::SkillTrust;
use indexmap::IndexMap;

use crate::schema::{Skill, SkillSource, parse_skill_file};

/// The names of the skills that ship with the app.
pub const BUILTIN_SKILL_NAMES: [&str; 2] = ["convert-plugin", "self-config"];

macro_rules! resources {
    ($($path:literal => $asset:literal),+) => {
        &[$(($path, || prompt!($asset))),+]
    };
}

type Text = fn() -> std::borrow::Cow<'static, str>;

/// The resources of a bundled skill, sorted by path.
pub(crate) fn resources(name: &str) -> &'static [(&'static str, Text)] {
    match name {
        "convert-plugin" => resources!(
            "references/deepseek-harness.md" => "skills/convert-plugin/references/deepseek-harness.md",
            "references/flecten-target.md" => "skills/convert-plugin/references/flecten-target.md",
            "references/oh-my-pi.md" => "skills/convert-plugin/references/oh-my-pi.md",
            "references/opencode-1.md" => "skills/convert-plugin/references/opencode-1.md",
            "references/opencode-2.md" => "skills/convert-plugin/references/opencode-2.md",
            "references/pi.md" => "skills/convert-plugin/references/pi.md"
        ),
        "self-config" => resources!(
            "playbooks/about-and-support.md" => "skills/self-config/playbooks/about-and-support.md",
            "playbooks/access-and-security.md" => "skills/self-config/playbooks/access-and-security.md",
            "playbooks/config-and-settings.md" => "skills/self-config/playbooks/config-and-settings.md",
            "playbooks/extensions-and-automation.md" => "skills/self-config/playbooks/extensions-and-automation.md",
            "playbooks/features-and-guides.md" => "skills/self-config/playbooks/features-and-guides.md",
            "playbooks/providers-and-models.md" => "skills/self-config/playbooks/providers-and-models.md",
            "playbooks/screens-and-shortcuts.md" => "skills/self-config/playbooks/screens-and-shortcuts.md",
            "playbooks/tool-map.md" => "skills/self-config/playbooks/tool-map.md"
        ),
        _ => &[],
    }
}

/// The `SKILL.md` of a bundled skill.
pub fn read_builtin_skill_file(name: &str) -> Option<String> {
    let text = match name {
        "convert-plugin" => prompt!("skills/convert-plugin/SKILL.md"),
        "self-config" => prompt!("skills/self-config/SKILL.md"),
        _ => return None,
    };
    Some(text.into_owned())
}

/// Where the files of a bundled skill are, so that scripts and paths in it work.
fn directory(name: &str) -> String {
    let mut roots: Vec<PathBuf> = Vec::new();
    roots.extend(paths::prompts_override());
    let exe = std::env::current_exe().ok();
    roots.extend(
        exe.as_deref()
            .and_then(|exe| exe.parent())
            .map(|dir| dir.join("prompts")),
    );
    #[cfg(debug_assertions)]
    roots.push(paths::resolve(
        &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../prompts"),
    ));
    roots.extend(std::env::current_dir().ok().map(|dir| dir.join("prompts")));
    roots
        .into_iter()
        .map(|root| root.join("skills").join(name))
        .find(|dir| dir.join("SKILL.md").exists())
        .map_or_else(
            || format!("builtin://{name}"),
            |dir| dir.to_string_lossy().into_owned(),
        )
}

/// The bundled skills, trusted unless the settings say otherwise.
pub fn builtin_skills(trust: Option<&IndexMap<String, SkillTrust>>) -> Vec<Skill> {
    let skill = |name: &str| {
        let directory = directory(name);
        let location = if directory.starts_with("builtin://") {
            format!("{directory}/SKILL.md")
        } else {
            PathBuf::from(&directory)
                .join("SKILL.md")
                .to_string_lossy()
                .into_owned()
        };
        let trusted = trust.and_then(|trust| trust.get(name)).copied();
        parse_skill_file(
            &read_builtin_skill_file(name)?,
            &location,
            &directory,
            SkillSource::Builtin,
            trusted.unwrap_or(SkillTrust::Trusted),
        )
        .skill
    };
    BUILTIN_SKILL_NAMES.into_iter().filter_map(skill).collect()
}
