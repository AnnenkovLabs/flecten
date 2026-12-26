//! Logins, contacts and imported files.

use fl_base::testing::temp_dir;
use fl_browser_vault::import_password_file;
use fl_proto_services::browser::{BrowserPrivacy, Contact, LoginImportResult, LoginSecretKind};
use serde_json::json;

use crate::common::{draft, library, password};

#[tokio::test]
async fn logins_are_saved_listed_revealed_and_merged_by_their_policy() {
    let dir = temp_dir();
    let vault = library(&dir);
    let code = json!({"code": "GEZDGNBVGY3TQOJQ", "notes": "note"});
    let saved = vault.save_login(draft(code)).await.unwrap();
    assert_eq!(saved.sites, ["example.com"]);
    assert!(saved.has_password && saved.has_code && saved.has_notes);
    assert!(!saved.weak && !saved.reused);
    let id = &saved.id;
    let reveal = async |what| vault.reveal(id.clone(), what).await.unwrap().value;
    vault
        .save_login(draft(json!({"id": id, "password": "second-Passw0rd!"})))
        .await
        .unwrap();
    assert!(
        vault
            .save_login(draft(json!({"id": id, "code": "!!"})))
            .await
            .is_err()
    );
    assert_eq!(reveal(LoginSecretKind::Previous).await, "Tr0ub4dor&3-horse");
    assert_eq!(reveal(LoginSecretKind::Notes).await, "note");
    vault
        .save_login(draft(json!({"id": id, "password": ""})))
        .await
        .unwrap();
    assert_eq!(reveal(LoginSecretKind::Password).await, "second-Passw0rd!");
    assert_eq!(reveal(LoginSecretKind::Code).await.len(), 6);

    // The same site and username from an import is the same login.
    let imported = password("example.com", "ADA@example.com", "password");
    vault.add(Vec::new(), vec![imported], None).await.unwrap();
    let other = json!({"sites": ["other.org"], "username": "b", "password": "password"});
    vault.save_login(draft(other)).await.unwrap();
    let items = vault.logins(String::new()).await.unwrap();
    assert_eq!(items.len(), 2);
    assert!(items.iter().all(|item| item.weak && item.reused));
    let found = vault.logins("OTHER".to_owned()).await.unwrap();
    assert_eq!((found.len(), &*found[0].username), (1, "b"));

    let use_on = async |host: &str| vault.use_logins(host.to_owned(), None).await.unwrap();
    assert!(use_on("example.com.evil.net").await.is_empty());
    assert!(use_on("evilexample.com").await.is_empty());
    let usable = use_on("login.example.com").await;
    assert_eq!(
        (&*usable[0].site, usable[0].password.as_deref()),
        ("example.com", Some("password"))
    );
    let ada = vault.logins("ada".to_owned()).await.unwrap();
    assert!(ada[0].used_at.is_some_and(|at| at > 0));
    assert_eq!(
        vault.code(id.clone()).await.unwrap().unwrap().value.len(),
        6
    );

    vault
        .save_login(draft(json!({"id": id, "use": "never", "password": ""})))
        .await
        .unwrap();
    assert_eq!(use_on("example.com").await[0].password, None);
    assert_eq!(vault.code(id.clone()).await.unwrap(), None);
    assert!(
        vault
            .passwords_for("example.com".to_owned())
            .await
            .unwrap()
            .is_empty()
    );

    vault
        .delete_logins(items.into_iter().map(|item| item.id).collect())
        .await
        .unwrap();
    assert!(vault.logins(String::new()).await.unwrap().is_empty());
}

#[tokio::test]
async fn contacts_and_privacy_live_in_the_vault() {
    let dir = temp_dir();
    let vault = library(&dir);
    let privacy = vault.privacy().await.unwrap();
    let expected = json!({"hideUsernames": true, "hideEmails": false, "hideContacts": true, "historyDays": 90});
    assert_eq!(serde_json::to_value(privacy).unwrap(), expected);
    vault
        .save_privacy(BrowserPrivacy {
            history_days: 0,
            ..privacy
        })
        .await
        .unwrap();
    assert_eq!(vault.privacy().await.unwrap().history_days, 0);
    let contact = |id: &str, label: &str, tel: &str| {
        let fields = json!({"tel": tel});
        let contact =
            json!({"id": id, "label": label, "fields": fields, "emails": [], "phones": []});
        Contact::parse(contact).unwrap()
    };
    vault
        .save_contact(contact("1", "home", "+1 555 0100"))
        .await
        .unwrap();
    vault
        .save_contact(contact("1", "home", "+1 555 0101"))
        .await
        .unwrap();
    let taken = vault
        .save_contact(contact("2", "Home", "+1 555 0100"))
        .await
        .unwrap_err();
    assert!(taken.message.contains("label"));
    assert_eq!(
        vault.contacts().await.unwrap(),
        [contact("1", "home", "+1 555 0101")]
    );
    vault.delete_contact("1".to_owned()).await.unwrap();
    assert!(vault.contacts().await.unwrap().is_empty());
}

#[tokio::test]
async fn password_files_of_browsers_and_password_managers_are_imported() {
    let dir = temp_dir();
    let vault = library(&dir);
    let chrome = "\u{feff}name,url,username,password,note\r\n\
        One,https://www.one.test/in,ada,\"a,\"\"b\"\"\",\"two\r\nlines\"\r\n\
        App,android://hash@app/,x,y,\r\nEmpty,https://e.test,x,,\r\n";
    let result = import_password_file(vault.clone(), chrome).await.unwrap();
    assert_eq!(
        result,
        LoginImportResult {
            sites: 1,
            cookies: 0,
            passwords: 1,
            unreadable: 2
        }
    );
    for text in [
        "Title,Url,Username,Password,OTPAuth,Favorite,Notes\n\
         1P,https://two.test,a,p2,otpauth://totp/x?secret=GEZDGNBV,false,n\n",
        "folder,favorite,type,name,notes,fields,reprompt,login_uri,login_username,login_password,login_totp\n\
         ,,login,BW,,,0,\"https://three.test,https://m.three.test\",a,p3,GEZDGNBV\n",
        "Title,URL,Username,Password,Notes,OTPAuth\nApple,four.test,a,p4,,steam://nope\n",
    ] {
        import_password_file(vault.clone(), text).await.unwrap();
    }
    let items = vault.logins(String::new()).await.unwrap();
    let found: Vec<_> = items
        .iter()
        .map(|item| (&*item.title, &*item.sites[0], item.has_code))
        .collect();
    let expected = [
        ("1P", "two.test", true),
        ("Apple", "four.test", false),
        ("BW", "three.test", true),
        ("One", "one.test", false),
    ];
    assert_eq!(found, expected);
    let one = vault.passwords_for("one.test".to_owned()).await.unwrap();
    assert_eq!(one[0].password, "a,\"b\"");
    let refused = import_password_file(vault, "title,secret\n1,2\n")
        .await
        .unwrap_err();
    assert!(refused.message.contains("password export"));
}
