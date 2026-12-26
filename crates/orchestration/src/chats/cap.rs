//! Chats led from another computer never get more than their leader has there: its access is checked
//! on top of the settings of this folder, and its process boundary is the stricter one.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use fl_app_config::{os_sandbox_for, permission_rules, sandbox_for};
use fl_base::Result;
use fl_config::{HarnessConfig, PermissionsConfig};
use fl_events::approval::{PermissionPolicy, PermissionRule};
use fl_ports::{ExecutionBoundary, PermissionEngine, SessionOptions};
use fl_proto_services::chats::{LedAccess, LedPermissions};

use super::links::ChatLinks;

/// Makes an engine that stands on the one of the project: the rules, and what happens to a
/// destructive operation that no rule names.
pub type CapEngine =
    Arc<dyn Fn(Vec<PermissionRule>, PermissionPolicy) -> Arc<dyn PermissionEngine> + Send + Sync>;

#[derive(Clone)]
struct Cap {
    access: LedAccess,
    engine: Option<Arc<dyn PermissionEngine>>,
}

/// The access of the leaders on other computers, by led chat.
pub struct LedCaps {
    cwd: PathBuf,
    engine: CapEngine,
    caps: Mutex<HashMap<String, Cap>>,
}

fn permissions(access: &LedPermissions) -> PermissionsConfig {
    PermissionsConfig {
        read: access.read,
        write: access.write,
        shell: access.shell,
        network: access.network,
        mcp: access.mcp,
        skill: access.skill,
        external_path: access.external_path,
        destructive: access.destructive,
        ..PermissionsConfig::default()
    }
}

impl LedCaps {
    /// Reads the caps of the chats led so far. No chat may run before that.
    pub async fn load(cwd: &Path, engine: CapEngine) -> Result<Arc<Self>> {
        let links = ChatLinks::new(cwd).list().await?;
        let caps = links
            .into_iter()
            .filter_map(|link| {
                Some((
                    link.chat,
                    Cap {
                        access: link.access?,
                        engine: None,
                    },
                ))
            })
            .collect();
        Ok(Arc::new(Self {
            cwd: cwd.to_owned(),
            engine,
            caps: Mutex::new(caps),
        }))
    }

    fn caps(&self) -> MutexGuard<'_, HashMap<String, Cap>> {
        self.caps.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Caps a chat from now on.
    pub(crate) fn set(&self, chat: &str, access: LedAccess) {
        self.caps().insert(
            chat.to_owned(),
            Cap {
                access,
                engine: None,
            },
        );
    }

    /// The settings with the stricter process boundary; unchanged for every other chat.
    pub fn config(&self, current: Arc<HarnessConfig>, chat: Option<&str>) -> Arc<HarnessConfig> {
        let caps = self.caps();
        let Some(cap) = chat.and_then(|chat| caps.get(chat)) else {
            return current;
        };
        let mut config = HarnessConfig::clone(&current);
        config.sandbox.enabled |= cap.access.sandbox.enabled;
        config.sandbox.allow_network &= cap.access.sandbox.allow_network;
        Arc::new(config)
    }

    /// Puts the cap of a chat into the options of its session; nothing for any other one.
    pub fn apply(&self, current: &Arc<HarnessConfig>, chat: &str, options: &mut SessionOptions) {
        let Some(cap) = self.caps().get(chat).cloned() else {
            return;
        };
        let engine = cap.engine.unwrap_or_else(|| {
            let own = permissions(&cap.access.permissions);
            let destructive = own.destructive;
            let config = HarnessConfig {
                permissions: own,
                ..HarnessConfig::clone(current)
            };
            let engine = (self.engine)(permission_rules(&config), destructive);
            if let Some(cap) = self.caps().get_mut(chat) {
                cap.engine = Some(Arc::clone(&engine));
            }
            engine
        });
        let capped = self.config(Arc::clone(current), Some(chat));
        let boundary = ExecutionBoundary {
            sandbox: sandbox_for(&capped, &self.cwd),
            os_sandbox: os_sandbox_for(&capped, &self.cwd).map(Arc::new),
        };
        options.permissions = Some(engine);
        options.boundary = boundary.clone();
        options.security = Some(Arc::new(move || boundary.clone()));
    }
}
