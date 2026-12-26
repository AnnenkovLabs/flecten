use std::path::PathBuf;

use fl_base::paths::home_dir;
use fl_base::{Error, Result};
use fl_daemon_core::Retention;

use super::{HostIo, usage};

#[derive(Debug)]
pub(super) struct Flags {
    pub profile: PathBuf,
    pub port: Option<u16>,
    pub retain: Option<Retention>,
    pub owned: bool,
    pub service: bool,
    pub server: bool,
    pub name: Option<String>,
    pub open: Option<String>,
    pub cwd: Option<String>,
    pub projectless: bool,
    pub json: bool,
    pub no_code: bool,
    pub positional: Vec<String>,
}

fn server_profile() -> PathBuf {
    #[cfg(unix)]
    if rustix::process::getuid().is_root() {
        return PathBuf::from("/var/lib/flecten");
    }
    home_dir().join(".flecten-server")
}

impl Flags {
    pub fn parse(argv: &[String], io: &HostIo) -> Result<Self> {
        let mut explicit = io.profile.clone().map(PathBuf::from);
        let mut flags = Self {
            profile: PathBuf::new(),
            port: None,
            retain: None,
            owned: false,
            service: false,
            server: false,
            name: None,
            open: None,
            cwd: None,
            projectless: false,
            json: false,
            no_code: false,
            positional: Vec::new(),
        };
        let mut args = argv.iter();
        while let Some(arg) = args.next() {
            let mut value = || -> Result<String> {
                let next = args.next().cloned();
                next.ok_or_else(|| usage(format!("Missing value for {arg}")))
            };
            match arg.as_str() {
                "--owned" => flags.owned = true,
                "--projectless" => flags.projectless = true,
                "--service" => flags.service = true,
                "--server" => flags.server = true,
                "--name" => flags.name = Some(value()?),
                "--json" => flags.json = true,
                "--no-code" => flags.no_code = true,
                "--profile" => explicit = Some(PathBuf::from(value()?)),
                "--open" => flags.open = Some(value()?),
                "--cwd" => flags.cwd = Some(value()?),
                "--port" => flags.port = Some(port(&value()?)?),
                "--retain" => {
                    let named = value()?;
                    let retain = Retention::ALL.iter().copied().find(|r| r.as_str() == named);
                    let wrong = || usage("Invalid --retain: expected clients or always");
                    flags.retain = Some(retain.ok_or_else(wrong)?);
                }
                other if other.starts_with('-') => {
                    return Err(usage(format!("Unknown option: {other}")));
                }
                other => flags.positional.push(other.to_owned()),
            }
        }
        // A server keeps its own profile unless told otherwise.
        let profile = explicit.unwrap_or_else(|| match flags.server {
            true => server_profile(),
            false => home_dir().join(".flecten"),
        });
        flags.profile = std::path::absolute(io.cwd.join(profile)).map_err(Error::from)?;
        Ok(flags)
    }

    /// `--cwd` as an absolute folder.
    pub fn folder(&self, io: &HostIo, value: Option<&str>) -> Result<String> {
        let path = io.cwd.join(value.unwrap_or("."));
        let path: PathBuf = std::path::absolute(path)?.components().collect();
        Ok(path.to_string_lossy().into_owned())
    }
}

fn port(value: &str) -> Result<u16> {
    let invalid = || usage("Invalid --port: expected 0 to 65535");
    value.trim().parse().map_err(|_| invalid())
}
