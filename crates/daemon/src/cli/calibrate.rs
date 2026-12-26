//! `calibrate <model>`: keeps what suits a model best beside the settings.

use fl_base::json::stringify_pretty;
use fl_base::time;
use fl_events::prompt_stamp::HarnessArchetype;
use fl_session::{
    CalibratedModelProfile, EditFormat, calibrated_profiles_path, compile_model_profile,
    load_calibrated_profile, save_calibrated_profile,
};
use fl_tool_util::{HashEditOp, HashOp, apply_hash_edits, format_hashline, hash_line};
use serde_json::{Value, json};

use super::args::split_model;
use super::{complain, out};

const HELP: &str = "Flecten Model Profile Calibrator

Usage:
  flecten calibrate <model> [options]

Options:
  --provider <id>               Optional provider id scope
  --archetype <type>            frontier-minimal | structured-open | guided-small
  --edit-format <fmt>           apply_patch | edit | hashline
  --python-edit-format <fmt>    apply_patch | edit | hashline
  --state-dir <path>            Override state directory for calibrated-profiles.json
  --inspect                     Print active resolved profile without saving
  -h, --help                    Show this help";

#[derive(Debug, Default)]
struct Options {
    model: Option<String>,
    provider: Option<String>,
    archetype: Option<HarnessArchetype>,
    edit_format: Option<EditFormat>,
    python_edit_format: Option<EditFormat>,
    state_dir: Option<String>,
    inspect: bool,
    help: bool,
}

fn parse(argv: &[String]) -> Result<Options, String> {
    let mut o = Options::default();
    let mut args = argv.iter();
    while let Some(arg) = args.next() {
        let flag = arg.as_str();
        let mut value = || -> Result<String, String> {
            let next = args.next().cloned();
            next.ok_or_else(|| format!("Missing value for {flag}"))
        };
        let invalid = |value: &str| format!("Invalid {flag}: \"{value}\"");
        let format = |name: String| {
            let found = EditFormat::ALL.iter().copied().find(|f| f.as_str() == name);
            found.ok_or_else(|| invalid(&name))
        };
        match flag {
            "-h" | "--help" => o.help = true,
            "--inspect" => o.inspect = true,
            "--provider" => o.provider = Some(value()?),
            "--archetype" => {
                let name = value()?;
                let all = HarnessArchetype::ALL.iter().copied();
                let found = all.clone().find(|a| a.as_str() == name);
                o.archetype = Some(found.ok_or_else(|| invalid(&name))?);
            }
            "--edit-format" => o.edit_format = Some(format(value()?)?),
            "--python-edit-format" => o.python_edit_format = Some(format(value()?)?),
            "--state-dir" => {
                let folder = std::path::absolute(value()?).map_err(|e| e.to_string())?;
                o.state_dir = Some(folder.to_string_lossy().into_owned());
            }
            other if other.starts_with('-') => return Err(format!("Unknown option: {other}")),
            other if o.model.is_none() => split_model(other, &mut o.provider, &mut o.model),
            _ => {}
        }
    }
    Ok(o)
}

/// The anchors of line edits: a line is found by its hash, and the edit changes that line only.
fn hashline_works() -> bool {
    let sample = "export const a = 1;\nexport const b = 2;\n";
    let anchor = format!("2:{}", hash_line("export const b = 2;"));
    let formatted = format_hashline(2, "export const b = 2;");
    let edit = HashEditOp {
        op: HashOp::Replace,
        start: anchor.clone(),
        end: None,
        content: Some("export const b = 3;".into()),
    };
    let applied = apply_hash_edits(sample, &[edit]);
    formatted.starts_with(&anchor)
        && applied.is_ok_and(|a| a.body == "export const a = 1;\nexport const b = 3;\n")
}

fn print(value: &Value) {
    out(&format!("{}\n", stringify_pretty(value)));
}

pub(super) fn run(argv: &[String]) -> u8 {
    let options = match parse(argv) {
        Ok(options) => options,
        Err(error) => {
            complain(&error);
            return 2;
        }
    };
    if options.help {
        out(&format!("{HELP}\n"));
        return 0;
    }
    let Some(model) = options.model.as_deref().filter(|model| !model.is_empty()) else {
        complain("Error: model id is required (example: flecten calibrate qwen3-coder)");
        return 2;
    };
    let provider = options.provider.as_deref();
    let state_dir = options.state_dir.as_deref();
    let base = compile_model_profile(model, provider);
    let path = || calibrated_profiles_path(state_dir);

    if options.inspect {
        let existing = load_calibrated_profile(model, provider, state_dir);
        let mut shown = json!({ "model": model });
        if let Some(provider) = provider {
            shown["provider"] = provider.into();
        }
        shown["calibrated"] = existing.is_some().into();
        shown["profilePath"] = path().to_string_lossy().into_owned().into();
        shown["resolved"] = json!({
            "family": base.family.as_str(),
            "archetype": base.archetype.as_str(),
            "editFormat": base.edit_format.as_str(),
            "pythonEditFormat": base.python_edit_format.as_str(),
            "keepWriteWithPatch": base.keep_write_with_patch,
            "reasoningSandwich": false,
        });
        print(&shown);
        return 0;
    }

    let checks = json!({ "hashlineOk": hashline_works() });
    let next = CalibratedModelProfile {
        model: model.to_owned(),
        provider: options.provider.clone(),
        archetype: options.archetype.unwrap_or(base.archetype),
        edit_format: options.edit_format.unwrap_or(base.edit_format),
        python_edit_format: options
            .python_edit_format
            .unwrap_or(base.python_edit_format),
        calibrated_at: time::now_iso(),
    };
    let saved = save_calibrated_profile(&next, state_dir).and_then(|()| {
        Ok(json!({
            "saved": true,
            "profilePath": path().to_string_lossy(),
            "checks": checks,
            "profile": serde_json::to_value(&next)?,
        }))
    });
    match saved {
        Ok(saved) => {
            print(&saved);
            0
        }
        Err(error) => {
            complain(&error.message);
            1
        }
    }
}
