//! The only settings an agent may write.
//!
//! Access mode, permissions, sandbox, trust, hooks, MCP commands, modules and provider keys or
//! addresses are deliberately absent: this list is what protects the person from an agent that was
//! talked into something.

use fl_proto::reasoning_effort::ReasoningEffort;

pub(super) const SECTIONS: [&str; 4] = ["general", "models", "history", "tools"];

/// The largest whole number every client reads exactly.
pub(super) const NO_MAXIMUM: i64 = 9_007_199_254_740_991;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Unset {
    Never,
    /// The object goes.
    Remove,
    /// Provider and model become empty.
    Blank,
}

#[derive(Debug, Clone, Copy)]
pub(super) enum Kind {
    Choice(&'static [&'static str]),
    Effort,
    Flag,
    Number(i64, i64),
    Text,
    /// A provider and model pair kept in the object at the setting's path; a role's model must be
    /// fit for an agent.
    Model {
        unset: Unset,
        role: bool,
    },
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Setting {
    pub(super) section: &'static str,
    pub(super) key: &'static str,
    pub(super) about: &'static str,
    pub(super) kind: Kind,
    /// Where the value is when that is not where the key says.
    path: Option<&'static str>,
    /// What an absent value means.
    pub(super) fallback: Option<&'static str>,
    /// `default` removes the value and returns to the built-in behaviour.
    pub(super) removable: bool,
}

impl Setting {
    /// Keys of the config down to the value; empty is the config itself.
    pub(super) fn path(&self) -> Vec<&'static str> {
        self.path
            .unwrap_or(self.key)
            .split('.')
            .filter(|step| !step.is_empty())
            .collect()
    }

    const fn at(mut self, path: &'static str) -> Self {
        self.path = Some(path);
        self
    }

    const fn or(mut self, fallback: &'static str) -> Self {
        self.fallback = Some(fallback);
        self
    }

    const fn removable(mut self) -> Self {
        self.removable = true;
        self
    }
}

const fn entry(
    section: &'static str,
    key: &'static str,
    about: &'static str,
    kind: Kind,
) -> Setting {
    Setting {
        section,
        key,
        about,
        kind,
        path: None,
        fallback: None,
        removable: false,
    }
}

const ROLE: Kind = Kind::Model {
    unset: Unset::Remove,
    role: true,
};
const BLANKABLE: Kind = Kind::Model {
    unset: Unset::Blank,
    role: false,
};
const REQUIRED: Kind = Kind::Model {
    unset: Unset::Never,
    role: false,
};

const fn number(min: i64) -> Kind {
    Kind::Number(min, NO_MAXIMUM)
}

/// The effort levels by name.
pub(super) fn efforts() -> Vec<&'static str> {
    ReasoningEffort::ALL
        .iter()
        .map(|effort| effort.as_str())
        .collect()
}

pub(super) fn find(key: &str) -> Option<&'static Setting> {
    SETTABLE.iter().find(|setting| setting.key == key)
}

pub(super) static SETTABLE: [Setting; 36] = [
    entry(
        "general",
        "ui.sendShortcut",
        "Key that sends a message",
        Kind::Choice(&["enter", "modifier-enter"]),
    ),
    entry(
        "general",
        "ui.followUpBehavior",
        "A message sent while working",
        Kind::Choice(&["queue", "steer"]),
    ),
    entry(
        "general",
        "sessions.autoResume",
        "Resume a run a crash interrupted",
        Kind::Flag,
    ),
    entry(
        "general",
        "sessions.maxConcurrent",
        "Tasks running at the same time",
        Kind::Number(1, 16),
    ),
    entry(
        "general",
        "voice.engine",
        "Speech recognition engine",
        Kind::Choice(&["api", "local"]),
    )
    .or("api"),
    entry(
        "general",
        "voice.language",
        "Spoken language, auto or an ISO 639 code",
        Kind::Text,
    )
    .or("auto"),
    entry("models", "model", "Main model for new chats", REQUIRED).at(""),
    entry(
        "models",
        "reasoning",
        "Reasoning level of the main model",
        Kind::Effort,
    )
    .removable(),
    entry(
        "models",
        "conversation.enabled",
        "Separate Talker and Worker agents",
        Kind::Flag,
    )
    .or("true"),
    entry("models", "conversation.talker", "Talker model", ROLE),
    entry("models", "conversation.worker", "Worker model", ROLE),
    entry("models", "twin.model", "Twin model", ROLE),
    entry(
        "models",
        "skills.scout.enabled",
        "Pick skills for each task in the background",
        Kind::Flag,
    )
    .or("true"),
    entry(
        "models",
        "skills.scout.model",
        "Model that picks skills",
        ROLE,
    ),
    entry(
        "models",
        "smallTasks",
        "Model for titles and other small tasks",
        BLANKABLE,
    ),
    entry("models", "vision", "Model that describes images", BLANKABLE),
    entry(
        "models",
        "translation.enabled",
        "Translate between the person and the model",
        Kind::Flag,
    )
    .or("false"),
    entry("models", "translation.model", "Translation model", REQUIRED).at("translation"),
    entry(
        "models",
        "translation.language",
        "Reply language, auto or a BCP 47 tag",
        Kind::Text,
    )
    .or("auto"),
    entry(
        "models",
        "translation.timeoutMs",
        "Translation timeout in milliseconds",
        Kind::Number(1000, 120_000),
    )
    .or("60000"),
    entry(
        "history",
        "checkpoints.shell",
        "Snapshots around shell commands",
        Kind::Flag,
    ),
    entry(
        "history",
        "checkpoints.keep",
        "Snapshots kept",
        Kind::Number(1, 10_000),
    ),
    entry(
        "history",
        "checkpoints.maxAgeDays",
        "Days a snapshot is kept",
        Kind::Number(1, 365),
    ),
    entry(
        "history",
        "checkpoints.maxFiles",
        "Files in one snapshot",
        Kind::Number(1, 20_000),
    ),
    entry(
        "history",
        "checkpoints.maxMegabytes",
        "Megabytes in one snapshot",
        Kind::Number(1, 4096),
    ),
    entry(
        "history",
        "sessions.retentionDays",
        "Days a chat is kept",
        number(1),
    ),
    entry("history", "sessions.maxSessions", "Chats kept", number(1)),
    entry(
        "history",
        "sessions.trashDays",
        "Days a deleted chat stays in the trash",
        number(0),
    ),
    entry(
        "tools",
        "terminal.scrollback",
        "Lines a terminal remembers",
        Kind::Number(1, 100_000),
    ),
    entry(
        "tools",
        "terminal.commandTimeoutMs",
        "Wait for a terminal command, milliseconds",
        Kind::Number(1, 600_000),
    ),
    entry(
        "tools",
        "terminal.jobTimeoutMs",
        "Longest a background command runs, milliseconds",
        number(1),
    )
    .removable(),
    entry(
        "tools",
        "terminal.notifyOnExit",
        "Notify when a background command ends",
        Kind::Flag,
    ),
    entry(
        "tools",
        "tools.maxOutputBytes",
        "Tool output limit in bytes",
        number(1),
    ),
    entry(
        "tools",
        "tools.maxOutputLines",
        "Tool output limit in lines",
        number(1),
    ),
    entry(
        "tools",
        "tools.bashTimeoutMs",
        "bash timeout in milliseconds",
        number(1),
    ),
    entry(
        "tools",
        "tools.readLimitLines",
        "Lines one read returns",
        number(1),
    ),
];
