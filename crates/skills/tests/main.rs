// Some tests are for Linux only, and what they use is not needed elsewhere.
#![cfg_attr(not(target_os = "linux"), allow(dead_code, unused_imports))]
mod background;
mod files;
mod limits;
mod scout;
mod tool;

use std::fs;
use std::path::Path;
use std::sync::Arc;

use fl_config::SkillSourceId;
use fl_skills::{DiscoverOptions, Skill, discover_skills};

/// Writes a project skill with the given frontmatter lines and body.
pub fn write_skill(cwd: &Path, name: &str, extra: &str, body: &str) {
    let directory = cwd.join(".flecten/skills").join(name);
    fs::create_dir_all(&directory).expect("skill folder");
    let text = format!("---\nname: {name}\ndescription: Use {name}\n{extra}---\n{body}\n");
    fs::write(directory.join("SKILL.md"), text).expect("skill file");
}

pub async fn project_skills(cwd: &Path) -> Arc<Vec<Skill>> {
    let options = DiscoverOptions {
        sources: Some(vec![SkillSourceId::ProjectFlecten]),
        ..DiscoverOptions::default()
    };
    Arc::new(discover_skills(cwd, options).await.skills)
}
