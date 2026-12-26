//! Whose sign-ins a browser opens with.

use fl_base::strings::trim;
use fl_base::{Error, Result};
use fl_browser_vault::VAULT_LOCKED;
use fl_proto_services::browser::MAIN_PROFILE;

use crate::service::BrowserService;

/// A browser that opened while the logins were locked, so its profile could not be told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Waiting {
    /// The profile it was to have; without one, the last of the project.
    pub wanted: Option<String>,
    /// Pages it had gone to by then: more of them mean that it was used.
    pub navigations: i64,
}

pub(crate) struct Meant {
    pub id: String,
    /// Empty for the main one.
    pub name: String,
    /// Names of the other profiles.
    pub others: Vec<String>,
    /// The logins are locked.
    pub locked: bool,
}

/// The name the agent and the person see.
pub(crate) fn shown(name: &str) -> &str {
    if name.is_empty() { MAIN_PROFILE } else { name }
}

impl BrowserService {
    /// The one asked for, by id or name, else the chat's own, else the project's last, else main.
    pub(crate) async fn profile(&self, asked: Option<&str>, own: Option<&str>) -> Result<Meant> {
        match self.saved_profile(asked, own).await {
            // The browser starts without any saved sign-ins, as its notice says.
            Err(error) if error.code == VAULT_LOCKED => Ok(Meant {
                id: MAIN_PROFILE.into(),
                name: String::new(),
                others: Vec::new(),
                locked: true,
            }),
            found => found,
        }
    }

    async fn saved_profile(&self, asked: Option<&str>, own: Option<&str>) -> Result<Meant> {
        let all = self.vault.profiles().await?;
        let wanted = match (asked.or(own), &self.project) {
            (Some(wanted), _) => wanted.to_owned(),
            (None, Some(project)) => self.vault.profile_for(project.clone()).await?,
            (None, None) => MAIN_PROFILE.to_owned(),
        };
        let named = trim(&wanted).to_lowercase();
        let found = all
            .iter()
            .find(|profile| profile.id == wanted || shown(&profile.name).to_lowercase() == named);
        let names = |skipped: Option<&str>| -> Vec<String> {
            let kept = all
                .iter()
                .filter(|profile| Some(profile.id.as_str()) != skipped);
            kept.map(|profile| shown(&profile.name).to_owned())
                .collect()
        };
        let Some(found) = found else {
            let listed = names(None).join(", ");
            let text = format!("There is no profile {wanted}. Profiles: {listed}.");
            return Err(Error::invalid(text));
        };
        if let (Some(_), Some(project)) = (asked, &self.project) {
            let remembered = self
                .vault
                .remember_profile(project.clone(), found.id.clone());
            remembered.await?;
        }
        Ok(Meant {
            id: found.id.clone(),
            name: found.name.clone(),
            others: names(Some(&found.id)),
            locked: false,
        })
    }
}
