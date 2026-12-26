//! Profiles keep sign-ins apart.

use fl_base::strings::trim;
use fl_base::{Error, Result, utf16};
use fl_proto_services::browser::{BrowserProfile, MAIN_PROFILE, ProfileDraft};

use crate::data::{Jar, Profile, VaultData};
use crate::sites::{fold_sites, host_of, host_of_url};

fn gone() -> Error {
    Error::invalid("That profile no longer exists.")
}

pub(crate) fn jar_of<'a>(data: &'a VaultData, id: Option<&str>) -> Result<&'a Jar> {
    match id.unwrap_or(MAIN_PROFILE) {
        MAIN_PROFILE => Ok(&data.main),
        id => {
            let profile = data.profiles.iter().find(|profile| profile.id == id);
            profile.map(|profile| &profile.jar).ok_or_else(gone)
        }
    }
}

pub(crate) fn jar_mut<'a>(data: &'a mut VaultData, id: Option<&str>) -> Result<&'a mut Jar> {
    match id.unwrap_or(MAIN_PROFILE) {
        MAIN_PROFILE => Ok(&mut data.main),
        id => {
            let profile = data.profiles.iter_mut().find(|profile| profile.id == id);
            profile.map(|profile| &mut profile.jar).ok_or_else(gone)
        }
    }
}

pub(crate) fn all_jars(data: &VaultData) -> impl Iterator<Item = &Jar> {
    std::iter::once(&data.main).chain(data.profiles.iter().map(|profile| &profile.jar))
}

fn view(id: &str, name: &str, jar: &Jar) -> BrowserProfile {
    let cookies: Vec<String> = jar
        .cookies
        .iter()
        .map(|cookie| host_of(&cookie.domain))
        .collect();
    let storage: Vec<String> = jar
        .storage
        .iter()
        .filter_map(|item| host_of_url(&item.origin))
        .collect();
    BrowserProfile {
        id: id.to_owned(),
        name: name.to_owned(),
        sites: fold_sites(&cookies, &[], &storage).len(),
    }
}

/// The main one first.
pub(crate) fn list_profiles(data: &VaultData) -> Vec<BrowserProfile> {
    let others = data
        .profiles
        .iter()
        .map(|profile| view(&profile.id, &profile.name, &profile.jar));
    std::iter::once(view(MAIN_PROFILE, "", &data.main))
        .chain(others)
        .collect()
}

pub(crate) fn save_profile(data: &mut VaultData, draft: &ProfileDraft) -> Result<BrowserProfile> {
    let name = trim(&draft.name);
    if name.is_empty() || utf16::len(name) > 40 {
        return Err(Error::invalid(
            "A profile needs a name of up to 40 characters.",
        ));
    }
    let wanted = name.to_lowercase();
    let id = draft.id.as_deref().filter(|id| !id.is_empty());
    let is_other = |profile: &Profile| Some(profile.id.as_str()) != id;
    // "main" is how the main one is named to the agent.
    let is_taken = wanted == MAIN_PROFILE
        || data
            .profiles
            .iter()
            .any(|other| is_other(other) && other.name.to_lowercase() == wanted);
    if is_taken {
        return Err(Error::invalid("Another profile already has that name."));
    }
    let at = match id {
        Some(id) => data
            .profiles
            .iter()
            .position(|profile| profile.id == id)
            .ok_or_else(gone)?,
        None => {
            let id = fl_base::hash::uuid();
            data.profiles.push(Profile {
                id,
                name: String::new(),
                jar: Jar::default(),
            });
            data.profiles.len() - 1
        }
    };
    let profile = &mut data.profiles[at];
    profile.name = name.to_owned();
    Ok(view(&profile.id, name, &profile.jar))
}

/// Its sign-ins go with it; its logins stay, for every profile.
pub(crate) fn delete_profile(data: &mut VaultData, id: &str) -> Result<()> {
    if id == MAIN_PROFILE {
        return Err(Error::invalid("The main profile cannot be deleted."));
    }
    data.profiles.retain(|profile| profile.id != id);
    for item in &mut data.items {
        item.profile.take_if(|profile| profile == id);
    }
    data.projects.retain(|_, used| used != id);
    Ok(())
}
