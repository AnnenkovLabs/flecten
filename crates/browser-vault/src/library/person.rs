//! The contacts of the person, their privacy, and the lock of the vault.

use std::sync::Arc;

use fl_base::{Error, Result};
use fl_proto_services::browser::{BrowserPrivacy, Contact, VaultPassword, VaultState};

use super::{Library, Work};
use crate::data::Item;
use crate::private::{Known, NamedLogin, PrivateSource};

impl Library {
    pub fn contacts(&self) -> Work<Vec<Contact>> {
        self.read(|data| Ok(data.contacts))
    }

    pub fn save_contact(&self, contact: Contact) -> Work<()> {
        self.update(move |data| {
            let label = contact.label.to_lowercase();
            // Placeholders name a contact by its label.
            let is_taken =
                |other: &Contact| other.id != contact.id && other.label.to_lowercase() == label;
            if data.contacts.iter().any(is_taken) {
                return Err(Error::invalid("Another contact already has that label."));
            }
            match data
                .contacts
                .iter_mut()
                .find(|other| other.id == contact.id)
            {
                Some(known) => *known = contact,
                None => data.contacts.push(contact),
            }
            Ok(())
        })
    }

    pub fn delete_contact(&self, id: String) -> Work<()> {
        self.update(move |data| {
            data.contacts.retain(|contact| contact.id != id);
            Ok(())
        })
    }

    pub fn privacy(&self) -> Work<BrowserPrivacy> {
        self.read(|data| Ok(data.privacy))
    }

    pub fn save_privacy(&self, privacy: BrowserPrivacy) -> Work<()> {
        self.update(move |data| {
            data.privacy = privacy;
            Ok(())
        })
    }

    pub fn state(&self) -> Result<VaultState> {
        self.0.state()
    }

    pub fn lock(&self) {
        self.0.lock();
    }

    pub fn unlock(&self, password: String) -> Work<()> {
        let store = Arc::clone(&self.0);
        Box::pin(async move { store.unlock(password).await })
    }

    /// Sets, changes or removes the password that locks the vault.
    pub fn change_password(&self, change: VaultPassword) -> Work<()> {
        let store = Arc::clone(&self.0);
        Box::pin(async move { store.change_password(change).await })
    }
}

impl PrivateSource for Library {
    fn known(&self) -> Work<Known> {
        self.read(|data| {
            let named = |item: Item| NamedLogin {
                id: item.id,
                sites: item.sites,
                username: item.username,
                created_at: item.created_at,
            };
            let logins = data.items.into_iter().map(named).collect();
            Ok(Known {
                privacy: data.privacy,
                contacts: data.contacts,
                logins,
            })
        })
    }
}
