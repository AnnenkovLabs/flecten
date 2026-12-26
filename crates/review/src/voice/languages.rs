//! The languages of this computer: system languages first, then keyboard layouts.

use std::process::Stdio;
use std::time::Duration;

use fl_base::{Abort, env};
use serde_json::Value;
use tokio::process::Command;

/// Language of each keyboard layout code, written as "layouts:language".
const LAYOUTS: &str = "us gb au nz za ng gh cm ie:en,ru:ru,ua:uk,by:be,kz:kk,de at ch:de,fr ca be:fr,\
    es latam:es,pt br:pt,it:it,nl:nl,pl:pl,cz:cs,sk:sk,si:sl,hr:hr,rs me:sr,ba:bs,mk:mk,bg:bg,ro md:ro,\
    hu:hu,gr:el,tr:tr,se:sv,no:no,dk:da,fi:fi,is:is,ee:et,lv:lv,lt:lt,mt:mt,al:sq,am:hy,ge:ka,\
    az:az,uz:uz,kg:ky,tj:tg,tm:tk,mn:mn,il:he,ara eg iq ma sy:ar,ir:fa,pk:ur,in:hi,bd:bn,\
    np:ne,lk:si,th:th,la:lo,kh:km,mm:my,vn:vi,id:id,my:ms,ph:en,cn tw:zh,jp:ja,kr:ko,et:am,ke tz:sw";

const WINDOWS_SCRIPT: &str = "(Get-WinUserLanguageList).LanguageTag -join ','";
const MAC_SCRIPT: &str = "ObjC.import('Foundation');ObjC.import('Carbon');const out=ObjC.deepUnwrap($.NSLocale.preferredLanguages);try{ObjC.bindFunction('TISCreateInputSourceList',['id',['id','bool']]);ObjC.bindFunction('TISGetInputSourceProperty',['id',['id','id']]);for(const s of $.TISCreateInputSourceList($(),false).js){const l=ObjC.deepUnwrap($.TISGetInputSourceProperty(s,$('TISPropertyInputSourceLanguages')));if(l&&l[0])out.push(l[0])}}catch(e){}out.join(',')";

/// Standard output of a system command; empty when it is missing, fails or takes over 5 s.
async fn output(program: &str, args: &[&str]) -> String {
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    match tokio::time::timeout(Duration::from_secs(5), command.output()).await {
        Ok(Ok(out)) if out.status.success() => fl_base::strings::lossy(out.stdout),
        _ => String::new(),
    }
}

fn language_of(tag: &str) -> Option<String> {
    let tag = tag.trim().replacen('_', "-", 1);
    let base = tag.split(['.', '@']).next().unwrap_or_default();
    if base == "C" || base == "POSIX" || !fl_config::is_language_tag(base) {
        return None;
    }
    let code = base.split('-').next()?.to_ascii_lowercase();
    let code = match code.as_str() {
        "iw" => "he",
        "in" => "id",
        "ji" => "yi",
        "mo" => "ro",
        "jw" => "jv",
        "tl" => "fil",
        other => other,
    };
    (code != "und" && code.len() <= 3).then(|| code.to_owned())
}

/// The layouts after `label` on its line, as `setxkbmap` and `localectl` print them.
fn listed(text: &str, label: &str) -> Vec<String> {
    text.lines()
        .find_map(|line| line.trim().strip_prefix(label))
        .map(|rest| rest.trim().split(',').map(str::to_owned).collect())
        .unwrap_or_default()
}

/// GVariant tuples read as JSON arrays once the brackets and quotes match.
fn gnome_layouts(text: &str) -> Vec<String> {
    let json = text
        .trim()
        .replace('(', "[")
        .replace(')', "]")
        .replace('\'', "\"");
    let sources: Vec<(String, String)> = fl_base::json::from_str(&json).unwrap_or_default();
    sources
        .into_iter()
        .filter(|(kind, _)| kind == "xkb")
        .map(|(_, layout)| layout.split('+').next().unwrap_or_default().to_owned())
        .collect()
}

async fn desktop_layouts() -> Vec<String> {
    let current = env::text("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let desktops: Vec<String> = current
        .to_lowercase()
        .split(':')
        .map(str::to_owned)
        .collect();
    let any = |names: &[&str]| names.iter().any(|n| desktops.iter().any(|d| d == n));
    if any(&["hyprland"]) {
        let text = output("hyprctl", &["-j", "getoption", "input:kb_layout"]).await;
        fl_base::json::parse(&text)
            .ok()
            .and_then(|v: Value| {
                v["str"]
                    .as_str()
                    .map(|s| s.split(',').map(str::to_owned).collect())
            })
            .unwrap_or_default()
    } else if any(&["gnome", "unity", "cinnamon", "budgie", "pantheon"]) {
        let args = ["get", "org.gnome.desktop.input-sources", "sources"];
        gnome_layouts(&output("gsettings", &args).await)
    } else if any(&["kde"]) {
        let config = env::text("XDG_CONFIG_HOME")
            .filter(|dir| !dir.trim().is_empty())
            .map_or_else(|| fl_base::paths::home_dir().join(".config"), Into::into);
        let text = tokio::fs::read_to_string(config.join("kxkbrc")).await;
        listed(&text.unwrap_or_default(), "LayoutList=")
    } else {
        Vec::new()
    }
}

fn layout_language(layout: &str) -> Option<&'static str> {
    LAYOUTS.split(',').find_map(|group| {
        let (layouts, language) = group.trim().split_once(':')?;
        layouts.split(' ').any(|l| l == layout).then_some(language)
    })
}

async fn linux_layouts() -> Vec<String> {
    let mut layouts = desktop_layouts().await;
    if layouts.is_empty() {
        layouts = listed(&output("setxkbmap", &["-query"]).await, "layout:");
    }
    if layouts.is_empty() {
        layouts = listed(&output("localectl", &["status"]).await, "X11 Layout:");
    }
    layouts
        .iter()
        .filter_map(|layout| layout_language(layout.trim()))
        .map(str::to_owned)
        .collect()
}

async fn language_tags() -> Vec<String> {
    let split = |text: String| text.split(',').map(str::to_owned).collect();
    if cfg!(windows) {
        let args = ["-NoProfile", "-NonInteractive", "-Command", WINDOWS_SCRIPT];
        return split(output("powershell", &args).await);
    }
    if cfg!(target_os = "macos") {
        let args = ["-l", "JavaScript", "-e", MAC_SCRIPT];
        return split(output("osascript", &args).await);
    }
    let mut tags: Vec<String> = env::text("LANGUAGE")
        .unwrap_or_default()
        .split(':')
        .map(str::to_owned)
        .collect();
    tags.extend(
        ["LC_ALL", "LC_MESSAGES", "LANG"]
            .into_iter()
            .filter_map(env::text),
    );
    tags.extend(linux_layouts().await);
    tags
}

fn codes(tags: &[String]) -> Vec<String> {
    let mut codes: Vec<String> = Vec::new();
    for code in tags.iter().filter_map(|tag| language_of(tag)) {
        if !codes.contains(&code) {
            codes.push(code);
        }
    }
    if codes.is_empty() {
        codes.push("en".to_owned());
    }
    codes
}

/// English when the computer names none. Fails only when stopped.
pub(super) async fn computer_languages(signal: &Abort) -> fl_base::Result<Vec<String>> {
    tokio::select! {
        biased;
        reason = signal.cancelled() => Err(reason),
        tags = language_tags() => Ok(codes(&tags)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_system_tags_and_desktop_layouts() {
        let tags: Vec<String> = ["ru_RU.UTF-8", "C", "en-US@euro", "ru", ""]
            .iter()
            .map(|t| (*t).to_owned())
            .collect();
        assert_eq!(codes(&tags), ["ru", "en"]);
        assert_eq!(codes(&[]), ["en"]);
        let gnome = gnome_layouts("[('xkb', 'ua+winkeys'), ('ibus', 'mozc-jp')]\n");
        assert_eq!(gnome, ["ua"]);
        assert_eq!(layout_language("ua"), Some("uk"));
        assert_eq!(layout_language("latam"), Some("es"));
        assert_eq!(listed("  layout:     us,ru\n", "layout:"), ["us", "ru"]);
    }
}
