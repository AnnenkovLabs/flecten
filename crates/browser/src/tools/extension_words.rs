//! How the model reads about extensions.

use fl_browser_extensions::{Installed, Prepared, browser_name, other_mode, permission_words};
use fl_proto_services::browser_extensions::{
    BrowserExtension, BrowserMode, ExtensionBuild, ExtensionMatch,
};

fn build_line(build: &ExtensionBuild) -> String {
    let mut notes = vec![format!("{} mode", build.mode.as_str())];
    if build.match_ == ExtensionMatch::Adapted {
        notes.push("adapted from the other browser".into());
    }
    if build.pending {
        notes.push("waits for the browser to restart".into());
    }
    match (build.has_popup, build.has_options) {
        (true, true) => notes.push("has popup and options".into()),
        (true, false) => notes.push("has popup".into()),
        (false, true) => notes.push("has options".into()),
        (false, false) => {}
    }
    let may = if build.permissions.is_empty() {
        String::new()
    } else {
        format!(" may: {}", permission_words(&build.permissions).join("; "))
    };
    let (name, version) = (browser_name(build.mode), &build.version);
    format!("    {name} {version} ({}){may}", notes.join(", "))
}

pub(super) fn row(extension: &BrowserExtension) -> String {
    let on = if extension.enabled {
        "on"
    } else {
        "switched off"
    };
    let first = format!("{}: {} ({on})", extension.id, extension.name);
    let builds = extension.builds.iter().map(build_line);
    std::iter::once(first)
        .chain(builds)
        .collect::<Vec<_>>()
        .join("\n")
}

/// What each browser's package may do, named together when they ask for the same.
pub(super) fn permissions_by_browser(extension: &BrowserExtension) -> String {
    let lines = extension.builds.iter().map(|build| {
        let words = permission_words(&build.permissions).join("; ");
        let words = if words.is_empty() {
            "no permissions".to_owned()
        } else {
            words
        };
        (browser_name(build.mode), words)
    });
    let lines: Vec<(&str, String)> = lines.collect();
    if let Some((_, words)) = lines.first()
        && lines.iter().all(|line| line.1 == *words)
    {
        let names: Vec<&str> = lines.iter().map(|line| line.0).collect();
        return format!("{}: {words}", names.join(" and "));
    }
    let lines = lines.iter().map(|(name, words)| format!("{name}: {words}"));
    lines.collect::<Vec<_>>().join(". ")
}

/// The choices when nothing says for certain what the other browser gets.
pub(super) fn choices(prepared: &Prepared) -> String {
    let offer = &prepared.offer;
    let Some(build) = offer.extension.builds.first() else {
        return String::new();
    };
    let (name, has) = (&offer.extension.name, browser_name(build.mode));
    let missing = browser_name(other_mode(build.mode));
    let mut lines = vec![format!(
        "Not installed yet: {name} has no certain {missing} version."
    )];
    lines.extend(prepared.failed.iter().map(ToString::to_string));
    lines.push("Call install again with the same from and one of these:".into());
    lines.extend(offer.candidates.iter().map(|found| {
        format!(
            "- other: \"{}\" ({} by {}, {} users)",
            found.from, found.name, found.author, found.users
        )
    }));
    if build.mode == BrowserMode::Browse {
        lines.push(
            "- other: the Chrome Web Store address of the same extension, if you know it".into(),
        );
    }
    if offer.adaptable {
        lines.push(
            "- other: \"adapt\" (this package with a changed manifest; parts of it may not work)"
                .into(),
        );
    }
    lines.push(format!(
        "- browsers: \"{}\" (only {has})",
        has.to_lowercase()
    ));
    lines.join("\n")
}

pub(super) fn outcome(installed: &Installed) -> String {
    let extension = &installed.extension;
    let builds = extension.builds.iter().map(|build| {
        let how = if build.match_ == ExtensionMatch::Adapted {
            ", adapted so parts of it may not work"
        } else {
            ""
        };
        let when = if build.pending {
            ", takes effect when that browser starts again"
        } else {
            ""
        };
        let (name, mode) = (browser_name(build.mode), build.mode.as_str());
        format!("{name} {} ({mode} mode{how}{when})", build.version)
    });
    let builds: Vec<String> = builds.collect();
    let first = format!(
        "{}, id {}: {}.",
        extension.name,
        extension.id,
        builds.join(" and ")
    );
    let lost = installed.failed.iter();
    std::iter::once(first)
        .chain(lost.map(|lost| format!("Not installed. {lost}")))
        .collect::<Vec<_>>()
        .join("\n")
}
