//! Where the sign-ins of MCP servers are kept. The secret store of the settings owns encryption,
//! locking, file permissions and the fallback. A sign-in is kept with the settings profile, so one
//! covers every project; older tokens were kept per folder and are still read from there.

use std::path::{Path, PathBuf};

use fl_base::fs::FileLock;
use fl_base::hash::sha256_hex;
use fl_base::time::now_ms;
use fl_base::{Abort, BoxFuture, Result};
use fl_config::{Secrets, load_secrets, save_secrets, wait_for_secret_writes};
use fl_mcp::McpSecureStore;

fn scope_of(owner: &str, resource: &str) -> String {
    let mut hash = sha256_hex(format!("{owner}\0{resource}").as_bytes());
    hash.truncate(32);
    hash
}

async fn read(folder: PathBuf, name: String) -> Option<String> {
    wait_for_secret_writes(&folder).await;
    load_secrets(&folder, vec![name.clone()])
        .await
        .shift_remove(&name)
}

/// The secrets of one server.
pub struct McpSecrets {
    home: PathBuf,
    cwd: PathBuf,
    scope: String,
    former: String,
}

impl McpSecrets {
    /// `resource` is the address of the server: another one never receives these values.
    pub fn new(cwd: &Path, server: &str, resource: &str) -> Self {
        let profile = fl_base::env::product("PROFILE");
        let profile = profile
            .as_deref()
            .map(str::trim)
            .filter(|path| !path.is_empty());
        Self::at(
            profile.map_or_else(|| cwd.to_owned(), PathBuf::from),
            cwd,
            server,
            resource,
        )
    }

    /// `new` with the folder of the profile given.
    pub fn at(home: PathBuf, cwd: &Path, server: &str, resource: &str) -> Self {
        Self {
            scope: scope_of(server, resource),
            former: scope_of(&cwd.to_string_lossy(), resource),
            home,
            cwd: cwd.to_owned(),
        }
    }

    fn key(&self, key: &str) -> String {
        format!("mcp.{}.{key}", self.scope)
    }

    fn former_key(&self, key: &str) -> String {
        format!("mcp.{}.{key}", self.former)
    }
}

impl McpSecureStore for McpSecrets {
    fn get(&self, key: &str) -> BoxFuture<'static, Result<Option<String>>> {
        let (home, cwd) = (self.home.clone(), self.cwd.clone());
        let (name, former, marker) = (self.key(key), self.former_key(key), self.key("signedOutAt"));
        Box::pin(async move {
            let current = read(home.clone(), name).await;
            // Every per-folder token was saved before any sign-out, so none survives one.
            if current.is_some() || read(home, marker).await.is_some_and(|at| !at.is_empty()) {
                return Ok(current);
            }
            Ok(read(cwd, former).await)
        })
    }

    fn set(&self, entries: Vec<(String, String)>) -> BoxFuture<'static, Result<()>> {
        let entries: Secrets = entries
            .into_iter()
            .map(|(key, value)| (self.key(&key), value))
            .collect();
        save_secrets(&self.home, entries, Vec::new())
    }

    fn delete(&self, key: &str) -> BoxFuture<'static, Result<()>> {
        let current = save_secrets(&self.home, Secrets::new(), vec![self.key(key)]);
        let (cwd, former) = (self.cwd.clone(), self.former_key(key));
        Box::pin(async move {
            current.await?;
            save_secrets(&cwd, Secrets::new(), vec![former]).await
        })
    }

    fn renewal_lock(&self) -> BoxFuture<'static, Result<Box<dyn Send>>> {
        let name = format!("mcp-{}.lock", self.scope);
        let path = fl_base::paths::project_paths(&self.home).flecten.join(name);
        Box::pin(async move {
            let lock = FileLock::acquire(&path, &Abort::new()).await?;
            Ok(Box::new(lock) as Box<dyn Send>)
        })
    }

    fn signed_out(&self) -> BoxFuture<'static, Result<()>> {
        let marker = Secrets::from_iter([(self.key("signedOutAt"), now_ms().to_string())]);
        save_secrets(&self.home, marker, Vec::new())
    }
}
