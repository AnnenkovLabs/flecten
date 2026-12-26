//! Profiles keep sign-ins apart.

use fl_base::testing::temp_dir;
use fl_browser_vault::StorageState;
use fl_proto_services::browser::{BrowserProfile, ProfileDraft};

use crate::common::{library, password, state};

fn named(name: &str) -> ProfileDraft {
    ProfileDraft {
        id: None,
        name: name.to_owned(),
    }
}

#[tokio::test]
async fn two_profiles_keep_their_own_sign_ins_and_logins_and_deleting_one_frees_them() {
    let dir = temp_dir();
    let vault = library(&dir);
    let work = vault.save_profile(named(" Work ")).await.unwrap().id;
    for taken in ["work", "Main"] {
        let refused = vault.save_profile(named(taken)).await.unwrap_err();
        assert!(refused.message.contains("that name"));
    }

    let nothing = StorageState::default;
    let (home, office) = (
        state(&[("sid", "home")], &[("a", "1")]),
        state(&[("sid", "office")], &[]),
    );
    vault.absorb(home.clone(), nothing(), None).await.unwrap();
    vault
        .absorb(office.clone(), nothing(), Some(work.clone()))
        .await
        .unwrap();
    assert_eq!(vault.storage_state(None).await.unwrap(), home);
    assert_eq!(
        vault.storage_state(Some(work.clone())).await.unwrap(),
        office
    );
    let listed = &vault.profiles().await.unwrap()[1];
    assert_eq!(
        *listed,
        BrowserProfile {
            id: work.clone(),
            name: "Work".to_owned(),
            sites: 1
        }
    );

    // A login that is already saved stays for every profile.
    for (username, profile) in [
        ("ann", None),
        ("ann-at-work", Some(&work)),
        ("ann", Some(&work)),
    ] {
        let entry = password("example.com", username, "synthetic-2");
        vault
            .add(Vec::new(), vec![entry], profile.cloned())
            .await
            .unwrap();
    }
    let names = async |profile| {
        let logins = vault
            .use_logins("example.com".to_owned(), profile)
            .await
            .unwrap();
        logins
            .into_iter()
            .map(|login| (login.username, login.password.is_some()))
            .collect::<Vec<_>>()
    };
    let name = |name: &str, is_open| (name.to_owned(), is_open);
    assert_eq!(
        names(Some(work.clone())).await,
        [name("ann-at-work", true), name("ann", true)]
    );
    assert_eq!(
        names(None).await,
        [name("ann", true), name("ann-at-work", false)]
    );

    vault
        .remember_profile("/project".to_owned(), work.clone())
        .await
        .unwrap();
    let used = async |project: &str| vault.profile_for(project.to_owned()).await.unwrap();
    assert_eq!(used("/project").await, work);
    assert_eq!(used("/elsewhere").await, "main");

    let refused = vault.delete_profile("main".to_owned()).await.unwrap_err();
    assert!(refused.message.contains("cannot be deleted"));
    vault.delete_profile(work.clone()).await.unwrap();
    assert_eq!(used("/project").await, "main");
    let logins = vault.logins(String::new()).await.unwrap();
    assert!(logins.len() == 2 && logins.iter().all(|login| login.profile.is_none()));
    let gone = vault.storage_state(Some(work.clone())).await.unwrap_err();
    assert!(gone.message.contains("no longer exists"));
    // A browser of the deleted profile closes late: nothing of it comes back.
    vault.absorb(office, nothing(), Some(work)).await.unwrap();
    assert_eq!(vault.storage_state(None).await.unwrap(), home);
}
