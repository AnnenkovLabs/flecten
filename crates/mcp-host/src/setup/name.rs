//! Names servers after their host, package or image.

use std::net::IpAddr;

const PREFIX_LABELS: [&str; 4] = ["mcp", "api", "www", "docs"];
/// Labels that belong to the public suffix before a country code, as in `co.uk`.
const SECOND_LEVEL: [&str; 4] = ["co", "com", "net", "org"];
const PACKAGE_RUNNERS: [&str; 5] = ["npx", "bunx", "uvx", "pipx", "pnpx"];
const DOCKER_VALUE_FLAGS: &str = "-e --env -v --volume -p --publish --name --network --mount -w \
    --workdir -u --user --entrypoint --platform --env-file -l --label --add-host -m --memory --cpus \
    --pull --restart -h --hostname --cap-add --cap-drop --security-opt --device --tmpfs --ulimit \
    --log-driver --gpus --shm-size --runtime --ipc --pid --dns";

fn capital(word: &str) -> String {
    let mut chars = word.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

pub(crate) fn remote_name(address: &str) -> String {
    let Ok(url) = url::Url::parse(address) else {
        return "server".into();
    };
    let host = url.host_str().unwrap_or_default();
    if !host.contains('.') || host.starts_with('[') || host.parse::<IpAddr>().is_ok() {
        return if host.is_empty() {
            "server".into()
        } else {
            host.to_owned()
        };
    }
    let mut labels: Vec<&str> = host.split('.').collect();
    let top = labels.pop().unwrap_or_default();
    if labels.len() > 1
        && top.len() == 2
        && labels
            .last()
            .is_some_and(|label| SECOND_LEVEL.contains(label))
    {
        labels.pop();
    }
    while labels.len() > 1 && PREFIX_LABELS.contains(&labels[0]) {
        labels.remove(0);
    }
    capital(labels.last().copied().unwrap_or(host))
}

/// The image of a `docker run` line and the variables it forwards by name.
pub(crate) fn docker_run(args: &[String]) -> (Option<&str>, Vec<&str>) {
    let mut forwarded = Vec::new();
    if args.first().map(String::as_str) != Some("run") {
        return (None, forwarded);
    }
    let mut words = args[1..].iter().map(String::as_str);
    while let Some(arg) = words.next() {
        if !arg.starts_with('-') {
            return (Some(arg), forwarded);
        }
        if !DOCKER_VALUE_FLAGS
            .split_whitespace()
            .any(|flag| flag == arg)
        {
            continue;
        }
        let value = words.next();
        if let Some(value) = value.filter(|value| !value.is_empty() && !value.contains('='))
            && (arg == "-e" || arg == "--env")
        {
            forwarded.push(value);
        }
    }
    (None, forwarded)
}

fn package_name<'a>(runner: &str, args: &'a [String]) -> Option<&'a str> {
    let mut words = args.iter().map(String::as_str);
    while let Some(arg) = words.next() {
        if matches!(arg, "-p" | "--package" | "--from") {
            words.next();
        } else if !arg.starts_with('-') && !(runner == "pipx" && arg == "run") {
            return Some(arg);
        }
    }
    None
}

/// The last part of a path, as a program or folder is named.
pub(crate) fn base_name(path: &str) -> &str {
    let path = path.trim_end_matches(['/', std::path::MAIN_SEPARATOR]);
    path.rsplit(['/', std::path::MAIN_SEPARATOR])
        .next()
        .unwrap_or(path)
}

pub(crate) fn local_name(command: &str, args: &[String]) -> String {
    let program = base_name(command);
    if PACKAGE_RUNNERS.contains(&program)
        && let Some(full) = package_name(program, args)
    {
        let slash = if full.starts_with('@') {
            full.find('/')
        } else {
            None
        };
        let scope = slash.map_or("", |slash| &full[1..slash]);
        let rest = &full[slash.map_or(0, |slash| slash + 1)..];
        let bare = rest.split('@').next().unwrap_or_default();
        let bare = bare.split("==").next().unwrap_or_default();
        let words: Vec<&str> = bare
            .split('-')
            .filter(|word| !word.is_empty() && *word != "mcp" && *word != "server")
            .collect();
        let joined = words.join(" ");
        let named = [joined.as_str(), scope, full]
            .into_iter()
            .find(|name| !name.is_empty());
        return capital(named.unwrap_or_default());
    }
    if program == "docker" || program == "podman" {
        let image = docker_run(args)
            .0
            .and_then(|image| image.rsplit('/').next())
            .unwrap_or_default();
        let untagged = image.split('@').next().unwrap_or_default();
        let name = untagged.split(':').next().unwrap_or_default();
        if !name.is_empty() {
            return name.to_owned();
        }
    }
    if program.is_empty() {
        "server".into()
    } else {
        program.to_owned()
    }
}
