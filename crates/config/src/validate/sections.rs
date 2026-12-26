use fl_proto::check::{count, ensure, join, len, opt_len, opt_trimmed, strings, trimmed, url};
use fl_proto::module_marketplace::marketplace_url;
use fl_proto::{Issue, Validate};
use indexmap::IndexMap;

use super::{Check, int};
use crate::schema::*;

const ANY: usize = usize::MAX;
const DAY_MS: u64 = 86_400_000;

pub(super) fn sections(config: &mut HarnessConfig, issues: &mut Vec<Issue>) {
    let version = config.schema_version == CONFIG_SCHEMA_VERSION;
    let results = [
        ensure(version, "", "schemaVersion", "Invalid input: expected 4"),
        len(&config.provider, 1, ANY, "", "provider"),
        len(&config.model, 1, ANY, "", "model"),
        opt_len(&config.variant, 1, ANY, "", "variant"),
        config
            .server
            .as_ref()
            .map_or(Ok(()), |s| opt_len(&s.name, 1, 80, "server", "name")),
        permissions(&config.permissions),
        config.voice.as_mut().map_or(Ok(()), voice),
        config.web_search.validate("webSearch"),
        config.images.validate("images"),
        config
            .twin
            .as_mut()
            .map_or(Ok(()), |t| t.model.validate("twin.model")),
        config.translation.as_ref().map_or(Ok(()), translation),
        config.conversation.talker.validate("conversation.talker"),
        config.conversation.worker.validate("conversation.worker"),
        skills(&mut config.skills),
        failover(&config.failover),
        transport(&config.transport),
        servers(&mut config.mcp.servers),
        config.hooks.validate("hooks"),
        terminal(&config.terminal),
        checkpoints(&config.checkpoints),
        sessions(&config.sessions),
        config.sandboxes.as_mut().map_or(Ok(()), |s| {
            opt_trimmed(&mut s.root, 1, 4096, "sandboxes", "root")
        }),
        budgets(&config.budgets),
        update(&config.update),
        opt_len(&config.telemetry.endpoint, 1, ANY, "telemetry", "endpoint"),
        config.modules.as_mut().map_or(Ok(()), modules),
        strings(&config.commands.dirs, ANY, 1, ANY, "commands", "dirs"),
        strings(&config.modes.dirs, ANY, 1, ANY, "modes", "dirs"),
        subagents(&mut config.subagents),
        int(config.catalog.ttl_ms, 1, u64::MAX, "catalog", "ttlMs"),
        context(&config.context),
        tools(&config.tools),
    ];
    issues.extend(results.into_iter().filter_map(Result::err));
}

fn permissions(permissions: &PermissionsConfig) -> Check {
    let timeout = permissions.approval_timeout_ms;
    int(timeout, 10_000, DAY_MS, "permissions", "approvalTimeoutMs")?;
    let hex =
        |key: &str| key.len() == 64 && key.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    for (index, rule) in permissions.rules.iter().enumerate() {
        let at = format!("permissions.rules.{index}");
        opt_len(&rule.tool, 1, ANY, &at, "tool")?;
        opt_len(&rule.path_prefix, 1, ANY, &at, "pathPrefix")?;
        opt_len(&rule.risk, 1, 64, &at, "risk")?;
        let valid = rule.request_key.as_deref().is_none_or(hex);
        ensure(valid, &at, "requestKey", "Invalid string")?;
        opt_len(&rule.target, 0, 10_000, &at, "target")?;
        opt_len(&rule.cwd, 1, ANY, &at, "cwd")?;
        opt_len(&rule.note, 0, 500, &at, "note")?;
    }
    Ok(())
}

fn voice(voice: &mut VoiceConfig) -> Check {
    len(&voice.provider, 0, 200, "voice", "provider")?;
    trimmed(&mut voice.model, 1, 200, "voice", "model")?;
    ensure(
        is_voice_language(&voice.language),
        "voice",
        "language",
        "Use auto or an ISO 639 code",
    )?;
    opt_len(&voice.local.model, 0, 100, "voice.local", "model")?;
    let Some(speech) = voice.speech.as_mut() else {
        return Ok(());
    };
    let at = "voice.speech";
    opt_len(&speech.provider, 0, 200, at, "provider")?;
    opt_trimmed(&mut speech.model, 1, 200, at, "model")?;
    trimmed(&mut speech.voice, 1, 200, at, "voice")?;
    let positive = speech.speed.is_finite() && speech.speed > 0.0;
    ensure(positive, at, "speed", "Expected a number above 0")?;
    trimmed(&mut speech.python, 1, 4096, at, "python")
}

fn is_voice_language(language: &str) -> bool {
    language == "auto"
        || (2..=3).contains(&language.len()) && language.bytes().all(|b| b.is_ascii_lowercase())
}

/// The shape of a BCP 47 tag: language, script, region, variants, extensions.
pub fn is_language_tag(tag: &str) -> bool {
    let mut parts = tag.split('-');
    let alpha = |p: &str| p.bytes().all(|b| b.is_ascii_alphabetic());
    let short =
        |p: &str| (1..=8).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_alphanumeric());
    let language = parts.next().unwrap_or_default();
    if !(alpha(language) && matches!(language.len(), 2 | 3 | 5..=8)) {
        return false;
    }
    // 0: a script may follow, 1: a region may follow, 2: only variants and extensions.
    let mut stage = 0;
    while let Some(part) = parts.next() {
        if !short(part) {
            return false;
        }
        match part.len() {
            1 => {
                let rest: Vec<&str> = parts.collect();
                return !rest.is_empty() && rest.iter().all(|p| short(p));
            }
            4 if stage == 0 && alpha(part) => stage = 1,
            2 if stage < 2 && alpha(part) => stage = 2,
            3 if stage < 2 && part.bytes().all(|b| b.is_ascii_digit()) => stage = 2,
            5..=8 => stage = 2,
            4 if part.as_bytes()[0].is_ascii_digit() => stage = 2,
            _ => return false,
        }
    }
    true
}

fn translation(translation: &TranslationConfig) -> Check {
    let path = "translation";
    len(&translation.provider, 1, ANY, path, "provider")?;
    len(&translation.language, 2, 35, path, "language")?;
    let known = translation.language == "auto" || is_language_tag(&translation.language);
    ensure(known, path, "language", "Use auto or a BCP 47 language tag")?;
    int(translation.timeout_ms, 1000, 120_000, path, "timeoutMs")
}

fn skills(skills: &mut SkillsConfig) -> Check {
    for key in skills.trust.iter().flat_map(IndexMap::keys) {
        len(key, 1, 256, "skills", "trust")?;
    }
    count(
        skills.sources.len(),
        0,
        SkillSourceId::ALL.len(),
        "skills",
        "sources",
    )?;
    skills
        .scout
        .as_mut()
        .map_or(Ok(()), |s| s.model.validate("skills.scout.model"))
}

fn failover(failover: &FailoverConfig) -> Check {
    count(failover.providers.len(), 0, 16, "failover", "providers")?;
    for (index, target) in failover.providers.iter().enumerate() {
        let at = format!("failover.providers.{index}");
        len(&target.provider, 1, ANY, &at, "provider")?;
        len(&target.model, 1, ANY, &at, "model")?;
    }
    int(failover.retry_budget, 0, 10, "failover", "retryBudget")?;
    int(failover.cooldown_ms, 1, 3_600_000, "failover", "cooldownMs")?;
    int(
        failover.failure_threshold,
        1,
        20,
        "failover",
        "failureThreshold",
    )
}

fn transport(transport: &TransportConfig) -> Check {
    int(transport.timeout_ms, 1, 600_000, "transport", "timeoutMs")?;
    int(
        transport.idle_timeout_ms,
        1,
        600_000,
        "transport",
        "idleTimeoutMs",
    )?;
    int(transport.retries, 0, 10, "transport", "retries")
}

fn is_server_id(id: &str) -> bool {
    let word = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
    id.len() <= 32
        && id.bytes().next().is_some_and(word)
        && id.bytes().all(|b| word(b) || b == b'_' || b == b'-')
}

fn servers(servers: &mut IndexMap<String, McpServerConfig>) -> Check {
    ensure(servers.len() <= 32, "", "mcp", "at most 32 MCP servers")?;
    for (id, server) in servers {
        let message =
            "server id must use lowercase letters, digits, _ or - and be at most 32 chars";
        ensure(is_server_id(id), "mcp.servers", id, message)?;
        mcp_server(server, &join("mcp.servers", id))?;
    }
    Ok(())
}

fn values(map: &IndexMap<String, String>, path: &str, key: &str, what: &str) -> Check {
    for (name, value) in map {
        len(name, 1, 128, path, key)?;
        len(value, 0, 8192, path, key)?;
    }
    ensure(map.len() <= 64, path, key, &format!("at most 64 {what}"))
}

pub(crate) fn mcp_server(server: &mut McpServerConfig, path: &str) -> Check {
    macro_rules! access {
        ($server:ident) => {{
            int($server.timeout_ms, 1000, 300_000, path, "timeoutMs")?;
            for (tools, key) in [
                (&$server.allow_tools, "allowTools"),
                (&$server.off_tools, "offTools"),
            ] {
                if let Some(tools) = tools {
                    strings(tools, 2000, 1, 256, path, key)?;
                }
            }
            int($server.context_tokens, 64, 100_000, path, "contextTokens")?;
            opt_trimmed(&mut $server.name, 1, 256, path, "name")?;
            if let Some(secrets) = &$server.secrets {
                strings(secrets, 64, 1, 128, path, "secrets")?;
            }
            opt_len(&$server.website, 0, 2048, path, "website")?;
            opt_len(&$server.icon, 0, 2048, path, "icon")?;
            opt_len(&$server.description, 0, 2000, path, "description")
        }};
    }
    match server {
        McpServerConfig::Http(server) => {
            url(&mut server.url, path, "url")?;
            let http = server.url.starts_with("http://") || server.url.starts_with("https://");
            ensure(http, path, "url", "MCP HTTP url must use http or https")?;
            values(&server.headers, path, "headers", "headers")?;
            if let Some(env) = &server.env {
                values(env, path, "env", "environment variables")?;
            }
            if let Some(oauth) = &server.oauth {
                let at = join(path, "oauth");
                opt_len(&oauth.client_id, 1, 512, &at, "clientId")?;
                opt_len(&oauth.client_secret, 1, 8192, &at, "clientSecret")?;
                strings(&oauth.scopes, 32, 1, 256, &at, "scopes")?;
            }
            opt_len(&server.protocol_version, 1, 64, path, "protocolVersion")?;
            access!(server)
        }
        McpServerConfig::Stdio(server) => {
            trimmed(&mut server.command, 1, 2048, path, "command")?;
            strings(&server.args, 128, 0, 8192, path, "args")?;
            values(&server.env, path, "env", "environment variables")?;
            opt_trimmed(&mut server.cwd, 1, 2048, path, "cwd")?;
            access!(server)
        }
    }
}

fn terminal(terminal: &TerminalConfig) -> Check {
    let path = "terminal";
    opt_len(&terminal.shell, 1, ANY, path, "shell")?;
    int(terminal.scrollback, 1, 100_000, path, "scrollback")?;
    int(
        terminal.command_timeout_ms,
        1,
        600_000,
        path,
        "commandTimeoutMs",
    )?;
    int(terminal.job_wait_ms, 1, 1_800_000, path, "jobWaitMs")?;
    int(terminal.job_timeout_ms, 1, u64::MAX, path, "jobTimeoutMs")?;
    if let Some(names) = &terminal.env_allowlist {
        strings(names, 64, 1, 128, path, "envAllowlist")?;
    }
    int(terminal.max_processes, 1, 4096, path, "maxProcesses")?;
    int(terminal.max_memory_mb, 1, 1_048_576, path, "maxMemoryMb")?;
    if let Some(Some(ports)) = terminal.ports {
        int(ports.min, 1, 65_535, "terminal.ports", "min")?;
        int(ports.max, 1, 65_535, "terminal.ports", "max")?;
        let message = "Minimum port must not exceed maximum port";
        ensure(ports.min <= ports.max, path, "ports", message)?;
    }
    Ok(())
}

fn checkpoints(checkpoints: &CheckpointsConfig) -> Check {
    let path = "checkpoints";
    int(checkpoints.max_files, 1, 20_000, path, "maxFiles")?;
    int(checkpoints.max_megabytes, 1, 4096, path, "maxMegabytes")?;
    int(checkpoints.keep, 1, 10_000, path, "keep")?;
    int(checkpoints.max_age_days, 1, 365, path, "maxAgeDays")
}

fn sessions(sessions: &SessionsConfig) -> Check {
    int(
        sessions.retention_days,
        1,
        u64::MAX,
        "sessions",
        "retentionDays",
    )?;
    int(
        sessions.max_sessions,
        1,
        u64::MAX,
        "sessions",
        "maxSessions",
    )?;
    int(sessions.max_concurrent, 1, 16, "sessions", "maxConcurrent")
}

fn budgets(budgets: &BudgetsConfig) -> Check {
    int(budgets.max_tokens, 1, u64::MAX, "budgets", "maxTokens")?;
    let positive = budgets.max_cost_usd.is_none_or(|cost| cost > 0.0);
    ensure(
        positive,
        "budgets",
        "maxCostUsd",
        "Too small: expected number to be >0",
    )?;
    int(
        budgets.max_wall_clock_ms,
        1,
        u64::MAX,
        "budgets",
        "maxWallClockMs",
    )
}

fn update(update: &UpdateConfig) -> Check {
    opt_len(&update.feed_url, 1, ANY, "update", "feedUrl")?;
    if let Some(github) = &update.github {
        for (name, key) in [(&github.owner, "owner"), (&github.repo, "repo")] {
            let valid = fl_base::paths::is_github_name(name);
            ensure(valid, "update.github", key, "Invalid input")?;
        }
    }
    Ok(())
}

fn modules(modules: &mut ModulesConfig) -> Check {
    let path = "modules";
    count(modules.marketplaces.len(), 0, 8, path, "marketplaces")?;
    for (index, address) in modules.marketplaces.iter_mut().enumerate() {
        marketplace_url(address, "modules.marketplaces", &index.to_string())?;
    }
    for (list, max, key) in [
        (&modules.dirs, 128, "dirs"),
        (&modules.roots, 16, "roots"),
        (&modules.development, 128, "development"),
        (&modules.disabled, 128, "disabled"),
        (&modules.interfaces, 32, "interfaces"),
    ] {
        strings(list, max, 1, ANY, path, key)?;
    }
    int(modules.max_active, 1, 32, path, "maxActive")?;
    int(
        modules.context_characters,
        1000,
        128_000,
        path,
        "contextCharacters",
    )
}

fn subagents(subagents: &mut SubagentsConfig) -> Check {
    strings(&subagents.dirs, ANY, 1, ANY, "subagents", "dirs")?;
    for (id, choice) in subagents.models.iter_mut().flatten() {
        len(id, 1, ANY, "subagents", "models")?;
        choice.validate(&join("subagents.models", id))?;
    }
    Ok(())
}

fn context(context: &ContextConfig) -> Check {
    int(context.window, 1, u64::MAX, "context", "window")?;
    int(
        context.working_set_tokens,
        1,
        u64::MAX,
        "context",
        "workingSetTokens",
    )?;
    int(
        context.prompt_budget,
        1,
        u64::MAX,
        "context",
        "promptBudget",
    )?;
    let levels = context
        .compact_warn
        .iter()
        .all(|level| (0.0..=100.0).contains(level));
    ensure(
        levels,
        "context",
        "compactWarn",
        "Expected numbers from 0 to 100",
    )?;
    ratio(context.output_budget_ratio, "context")
}

fn ratio(value: f64, path: &str) -> Check {
    let message = "Expected a number above 0 and at most 1";
    ensure(
        value > 0.0 && value <= 1.0,
        path,
        "outputBudgetRatio",
        message,
    )
}

fn tools(tools: &ToolsConfig) -> Check {
    for (value, key) in [
        (tools.max_output_bytes, "maxOutputBytes"),
        (tools.max_output_lines, "maxOutputLines"),
        (tools.bash_timeout_ms, "bashTimeoutMs"),
        (tools.read_limit_lines, "readLimitLines"),
    ] {
        int(value, 1, u64::MAX, "tools", key)?;
    }
    int(tools.retry_attempts, 0, 10, "tools", "retryAttempts")?;
    int(tools.retry_backoff_ms, 0, 60_000, "tools", "retryBackoffMs")?;
    ratio(tools.output_budget_ratio, "tools")
}
