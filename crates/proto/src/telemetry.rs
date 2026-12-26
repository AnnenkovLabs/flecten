//! Telemetry settings state and the events the window may report.

use serde::{Deserialize, Serialize};

use crate::check::{len, opt_len};
use crate::{Issue, Validate, parsed, str_enum};

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TelemetryStatus {
    pub enabled: bool,
    #[serde(default = "default_true")]
    pub diagnostics: bool,
    #[serde(default = "default_true")]
    pub usage: bool,
    pub active: bool,
    pub disabled_by_env: bool,
    pub configured: bool,
    pub host: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub distinct_id: Option<String>,
}

str_enum!(TelemetryCategory { Diagnostics = "diagnostics", Usage = "usage" });

/// Which consent an event needs.
pub fn telemetry_event_category(event: &str) -> TelemetryCategory {
    const USAGE: [&str; 7] = [
        "ui.screen_viewed",
        "ui.action",
        "app.deep_link",
        "run.started",
        "run.finished",
        "tool.executed",
        "context.compacted",
    ];
    if USAGE.contains(&event) || event.starts_with("feature.") {
        TelemetryCategory::Usage
    } else {
        TelemetryCategory::Diagnostics
    }
}

str_enum!(TelemetryLocale { En = "en", ZhHans = "zh-Hans", PtBr = "pt-BR", Es = "es", Ja = "ja", Uk = "uk", Ru = "ru" });
str_enum!(TelemetryScreen {
    Agent = "agent", Ide = "ide", Twin = "twin", Kanban = "kanban", Review = "review",
    Settings = "settings", Subagent = "subagent", Module = "module",
});
str_enum!(TelemetrySurface {
    Thread = "thread", Changes = "changes", Git = "git", History = "history", Terminal = "terminal",
    Browser = "browser",
    Worker = "worker", Subagent = "subagent", Module = "module", Ide = "ide", Twin = "twin",
    Kanban = "kanban", Review = "review", SettingsGeneral = "settings:general",
    SettingsAppearance = "settings:appearance", SettingsThemes = "settings:themes",
    SettingsModels = "settings:models", SettingsProviders = "settings:providers",
    SettingsPermissions = "settings:permissions", SettingsTools = "settings:tools",
    SettingsSchedule = "settings:schedule", SettingsDictionary = "settings:dictionary",
    SettingsMcp = "settings:mcp", SettingsBrowser = "settings:browser", SettingsHooks = "settings:hooks", SettingsSkills = "settings:skills",
    SettingsModules = "settings:modules", SettingsRemote = "settings:remote",
    SettingsServer = "settings:server", SettingsAbout = "settings:about",
});
str_enum!(TelemetryUiAction {
    SplitToggle = "split_toggle", SidebarToggle = "sidebar_toggle", SlashCommand = "slash_command",
    SummaryNavigate = "summary_navigate", ThreadExportMd = "thread_export_md",
    FileViewerOpen = "file_viewer_open", LocaleChanged = "locale_changed",
    ScaleChanged = "scale_changed", ThemeChanged = "theme_changed", NewTask = "new_task",
    ProjectSwitch = "project_switch", ModelPickerOpen = "model_picker_open",
});
str_enum!(TelemetryActionTarget {
    Undo = "undo", Redo = "redo", Checkpoints = "checkpoints", Terminal = "terminal", New = "new",
    Clear = "clear", Permissions = "permissions", Export = "export", Model = "model",
    Compact = "compact", Search = "search", Continue = "continue", Custom = "custom",
    Settings = "settings", Panel = "panel", File = "file", Models = "models", Focus = "focus",
    Split = "split", Open = "open", Close = "close", Project = "project",
    Projectless = "projectless", En = "en", ZhHans = "zh-Hans", PtBr = "pt-BR", Es = "es", Ja = "ja",
    Uk = "uk", Ru = "ru",
});
str_enum!(ViewLayout { Focus = "focus", Split = "split" });
str_enum!(ViewportBucket { Compact = "compact", Standard = "standard", Wide = "wide" });
str_enum!(UiErrorSource { WindowError = "window_error", UnhandledRejection = "unhandled_rejection" });
str_enum!(UpdaterPhase { Available = "available", Downloaded = "downloaded", Installed = "installed", Error = "error" });
str_enum!(UpdaterChannel { Stable = "stable", Beta = "beta" });
str_enum!(UpdaterErrorKind {
    Network = "network", Signature = "signature", Checksum = "checksum", Manifest = "manifest",
    Unknown = "unknown",
});
str_enum!(DeepLinkKind { Session = "session" });
str_enum!(CrashSource { Shell = "shell", Renderer = "renderer", Sidecar = "sidecar" });
str_enum!(ShellErrorKind {
    AgentInvalidJson = "agent_invalid_json", ProjectLocked = "project_locked",
    StartupFailed = "startup_failed", RendererLoadFailed = "renderer_load_failed",
    RendererUnresponsive = "renderer_unresponsive", RendererResponsive = "renderer_responsive",
    IpcValidationFailed = "ipc_validation_failed",
});

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScreenViewed {
    pub screen: TelemetryScreen,
    pub surface: TelemetrySurface,
    pub layout: ViewLayout,
    pub viewport_bucket: ViewportBucket,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UiActionTaken {
    pub action: TelemetryUiAction,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<TelemetryActionTarget>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UiErrorSeen {
    pub source: UiErrorSource,
    pub error_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub screen: Option<TelemetryScreen>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub surface: Option<TelemetrySurface>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub has_stack: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UiLocale {
    pub locale: TelemetryLocale,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdaterStateSeen {
    pub state: UpdaterPhase,
    pub channel: UpdaterChannel,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_kind: Option<UpdaterErrorKind>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeepLinkOpened {
    pub kind: DeepLinkKind,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AppCrashed {
    pub source: CrashSource,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signal: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub restart_count: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShellError {
    pub kind: ShellErrorKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_code: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
}

/// An event from the window or the shell; also the body of the `telemetry.track` command.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", content = "properties")]
pub enum TelemetryClientEvent {
    #[serde(rename = "ui.screen_viewed")]
    ScreenViewed(ScreenViewed),
    #[serde(rename = "ui.action")]
    UiAction(UiActionTaken),
    #[serde(rename = "ui.error")]
    UiError(UiErrorSeen),
    #[serde(rename = "ui.locale")]
    UiLocale(UiLocale),
    #[serde(rename = "updater.state")]
    UpdaterState(UpdaterStateSeen),
    #[serde(rename = "app.deep_link")]
    DeepLink(DeepLinkOpened),
    #[serde(rename = "app.crashed")]
    Crashed(AppCrashed),
    #[serde(rename = "shell.error")]
    ShellError(ShellError),
}

impl Validate for TelemetryClientEvent {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        match self {
            Self::UiError(seen) => len(&seen.error_name, 1, 64, path, "properties.error_name"),
            Self::UpdaterState(seen) => opt_len(
                &seen.target_version,
                1,
                32,
                path,
                "properties.target_version",
            ),
            Self::Crashed(crash) => {
                opt_len(&crash.error_name, 1, 64, path, "properties.error_name")?;
                opt_len(&crash.signal, 1, 32, path, "properties.signal")?;
                Ok(())
            }
            _ => Ok(()),
        }
    }
}

parsed!(TelemetryClientEvent);
