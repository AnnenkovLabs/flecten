use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

/// The variable `name`, trimmed, or nothing when it is unset or blank.
pub fn text(name: &str) -> Option<String> {
    let value = std::env::var(name).ok()?;
    let value = value.trim();
    (!value.is_empty()).then(|| value.to_owned())
}

/// `FLECTEN_<suffix>`, or `LIQUID_<suffix>` for launchers of the former name. An empty
/// `FLECTEN_` value still wins.
pub fn product(suffix: &str) -> Option<String> {
    product_from(suffix, &|name| std::env::var(name).ok())
}

/// `product`, read from another environment.
pub fn product_from(suffix: &str, read: &dyn Fn(&str) -> Option<String>) -> Option<String> {
    read(&format!("FLECTEN_{suffix}")).or_else(|| read(&format!("LIQUID_{suffix}")))
}

/// The program `name` on `PATH`, or `name` itself when it is a path to a program.
pub fn which(name: &str) -> Option<PathBuf> {
    which_in(name, &std::env::var_os("PATH").unwrap_or_default())
}

/// `which` with the search path of another environment.
pub fn which_in(name: &str, search: &OsStr) -> Option<PathBuf> {
    if name.is_empty() {
        return None;
    }
    let suffixes = suffixes(name);
    let is_path = name.contains('/') || (cfg!(windows) && name.contains('\\'));
    if is_path {
        return find(&crate::paths::resolve(Path::new(name)), &suffixes);
    }
    std::env::split_paths(search)
        .filter(|directory| !directory.as_os_str().is_empty())
        .find_map(|directory| find(&directory.join(name), &suffixes))
}

fn find(base: &Path, suffixes: &[OsString]) -> Option<PathBuf> {
    suffixes.iter().find_map(|suffix| {
        let mut path = base.as_os_str().to_owned();
        path.push(suffix);
        let path = PathBuf::from(path);
        is_executable(&path).then_some(path)
    })
}

#[cfg(unix)]
fn suffixes(_name: &str) -> Vec<OsString> {
    vec![OsString::new()]
}

/// Windows runs only the extensions in `PATHEXT`; a name that already has one is tried as it is.
#[cfg(windows)]
fn suffixes(name: &str) -> Vec<OsString> {
    let known = std::env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".to_owned());
    let known: Vec<&str> = known
        .split(';')
        .filter(|extension| !extension.is_empty())
        .collect();
    let lower = name.to_lowercase();
    let mut suffixes = Vec::new();
    if known
        .iter()
        .any(|extension| lower.ends_with(&extension.to_lowercase()))
    {
        suffixes.push(OsString::new());
    }
    suffixes.extend(known.into_iter().map(OsString::from));
    suffixes
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    path.is_file() && rustix::fs::access(path, rustix::fs::Access::EXEC_OK).is_ok()
}

#[cfg(windows)]
fn is_executable(path: &Path) -> bool {
    path.is_file()
}

/// The name of this computer as other computers show it.
pub fn host_name() -> String {
    #[cfg(unix)]
    {
        rustix::system::uname()
            .nodename()
            .to_string_lossy()
            .into_owned()
    }
    #[cfg(not(unix))]
    {
        text("COMPUTERNAME").unwrap_or_default()
    }
}

/// The release of the operating system, such as `6.9.1-arch1` or `10.0.22631`; empty when unknown.
pub fn os_release() -> String {
    #[cfg(unix)]
    {
        rustix::system::uname()
            .release()
            .to_string_lossy()
            .into_owned()
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW keeps a console from flashing.
        let output = std::process::Command::new("cmd")
            .args(["/C", "ver"])
            .creation_flags(0x0800_0000)
            .output();
        let text = output.map(|output| String::from_utf8_lossy(&output.stdout).into_owned());
        let text = text.unwrap_or_default();
        let inside = text
            .split_once('[')
            .and_then(|(_, rest)| rest.split_once(']'));
        let version = inside.and_then(|(inside, _)| inside.split_whitespace().last());
        version.map_or(String::new(), |version| {
            version.split('.').take(3).collect::<Vec<_>>().join(".")
        })
    }
}
