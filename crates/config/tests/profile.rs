//! One profile for all projects, and where its keys are kept.

use std::path::Path;

use fl_base::testing::{TempDir, temp_dir};
use fl_config::{
    HarnessConfig, LoadEnv, SaveOptions, bind_provider_credential, load_config_with,
    save_config_with, secrets_path,
};
use fl_events::approval::PermissionPolicy;
use serde_json::{Value, json};

use crate::{load, read, write};

struct Fixture {
    root: TempDir,
    env: LoadEnv,
}

impl Fixture {
    /// A project with its own settings and key, and a profile that nothing was ever put in.
    async fn new() -> Self {
        let root = temp_dir();
        let first = root.join("first");
        std::fs::create_dir(&first).unwrap();
        write(
            &first,
            &json!({
                "useDefaults": false, "provider": "personal", "model": "personal-model",
                "providers": { "personal": {
                    "protocol": "openai-chat", "baseUrl": "https://personal.invalid/v1", "apiKey": "profile-test-key",
                    "models": { "personal-model": { "context": 32_768, "output": 4096,
                        "variants": { "careful": { "reasoning": "high" } } } }
                } },
                "ui": { "sendShortcut": "modifier-enter", "followUpBehavior": "steer" },
                "permissions": { "shell": "allow" },
                "hooks": { "preToolUse": [{ "command": "project-only-hook" }] }
            }),
        );
        let config = load(&first).await.unwrap();
        save_config_with(&first, &config, SaveOptions::default(), LoadEnv::default())
            .await
            .unwrap();
        let profile = root.join("profile").to_string_lossy().into_owned();
        let env = LoadEnv {
            profile: Some(profile),
            ..LoadEnv::default()
        };
        Self { root, env }
    }

    async fn load(&self, project: &str) -> HarnessConfig {
        load_config_with(&self.root.join(project), None, self.env.clone())
            .await
            .unwrap()
    }

    async fn save(&self, project: &str, config: &HarnessConfig, clear: &[&str]) {
        let options = SaveOptions {
            clear_secrets: clear.iter().map(|&name| name.to_owned()).collect(),
            ..SaveOptions::default()
        };
        save_config_with(&self.root.join(project), config, options, self.env.clone())
            .await
            .unwrap();
    }

    fn text(&self, path: &str) -> String {
        std::fs::read_to_string(self.root.join(path)).unwrap()
    }
}

fn key(config: &HarnessConfig) -> Option<&str> {
    config.providers["personal"].api_key.as_deref()
}

#[tokio::test]
async fn the_first_project_fills_the_profile_and_every_other_one_uses_it() {
    let f = Fixture::new().await;
    let original = f.text("first/flecten.config.json");
    f.load("first").await;
    let mut second = f.load("second").await;
    assert_eq!(
        (second.provider.as_str(), second.model.as_str()),
        ("personal", "personal-model")
    );
    assert_eq!(key(&second), Some("profile-test-key"));
    let shown = json!(second);
    let model = &shown["providers"]["personal"]["models"]["personal-model"];
    assert_eq!(
        model["variants"],
        json!({ "careful": { "reasoning": "high" } })
    );
    assert_eq!(
        shown["ui"],
        json!({ "sendShortcut": "modifier-enter", "followUpBehavior": "steer" })
    );
    assert_eq!(shown["permissions"]["shell"], "allow");
    assert_eq!(
        shown["hooks"]["preToolUse"][0]["command"],
        "project-only-hook"
    );

    second.permissions.shell = PermissionPolicy::Deny;
    f.save("second", &second, &[]).await;
    let first = f.load("first").await;
    assert_eq!(
        (first.permissions.shell, key(&first)),
        (PermissionPolicy::Deny, Some("profile-test-key"))
    );
    assert!(
        !f.text("profile/flecten.config.json")
            .contains("profile-test-key")
    );
    assert_eq!(f.text("first/flecten.config.json"), original);

    // The profile wins over a project file, even over one that cannot be read.
    std::fs::write(
        f.root.join("second/flecten.config.json"),
        "invalid local JSON",
    )
    .unwrap();
    assert_eq!(f.load("second").await.provider, "personal");
    f.save("second", &second, &["personal"]).await;
    assert_eq!(f.text("second/flecten.config.json"), "invalid local JSON");
    assert_eq!(key(&f.load("first").await), None);
}

#[tokio::test]
async fn a_named_file_is_apart_from_the_profile_and_keeps_its_own_keys() {
    let f = Fixture::new().await;
    f.load("first").await;
    let path = f.root.join("first/flecten.config.json");
    let env = LoadEnv {
        config: Some(path.to_string_lossy().into_owned()),
        ..f.env.clone()
    };
    let mut config = load_config_with(&f.root.join("second"), None, env.clone())
        .await
        .unwrap();
    assert_eq!((config.provider.as_str(), key(&config)), ("personal", None));
    config.max_output_tokens = 8192;
    let second = f.root.join("second");
    let saved = save_config_with(&second, &config, SaveOptions::default(), env)
        .await
        .unwrap();
    assert_eq!(
        (saved.as_path(), &read(&path)["maxOutputTokens"]),
        (path.as_path(), &json!(8192))
    );
    assert!(!second.join("flecten.config.json").exists());

    let explicit = second.join("explicit.config.json");
    let options = SaveOptions {
        path: Some(explicit.clone()),
        ..SaveOptions::default()
    };
    save_config_with(&second, &config, options, f.env.clone())
        .await
        .unwrap();
    assert!(explicit.exists() && !second.join("flecten.config.json").exists());
}

fn stored(directory: &Path, input: &Value, value: &str) -> String {
    let provider = serde_json::from_value(input["providers"]["test"].clone()).unwrap();
    std::fs::create_dir_all(directory).unwrap();
    let secrets =
        json!({ "test": bind_provider_credential(&provider, value).unwrap() }).to_string();
    std::fs::write(directory.join("secrets.json"), &secrets).unwrap();
    secrets
}

/// Keys of the former data folder are there before the settings are read.
#[cfg(unix)]
#[tokio::test]
async fn keys_of_the_former_folder_move_with_it() {
    let input = json!({ "useDefaults": false, "provider": "test", "model": "test",
        "providers": { "test": { "protocol": "openai-chat", "baseUrl": "http://127.0.0.1:1" } } });
    let (project, profile) = (temp_dir(), temp_dir());
    write(&project, &input);
    stored(&project.join(".liquid"), &input, "project-credential");
    let config = load(&project).await.unwrap();
    assert_eq!(
        config.providers["test"].api_key.as_deref(),
        Some("project-credential")
    );

    write(&profile, &input);
    let secrets = stored(&profile.join(".liquid"), &input, "profile-credential");
    let env = LoadEnv {
        profile: Some(profile.to_string_lossy().into_owned()),
        ..LoadEnv::default()
    };
    let config = load_config_with(&project, None, env).await.unwrap();
    assert_eq!(
        config.providers["test"].api_key.as_deref(),
        Some("profile-credential")
    );
    assert_eq!(
        std::fs::read_to_string(secrets_path(&profile)).unwrap(),
        secrets
    );
    assert_eq!(
        profile.join(".liquid").canonicalize().unwrap(),
        profile.join(".flecten").canonicalize().unwrap()
    );
}
