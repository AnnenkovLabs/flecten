use fl_base::testing::temp_dir;
use fl_config::{
    LoadEnv, SaveOptions, default_config, load_config_with, load_secrets, save_config_with,
    save_secrets, secrets_path,
};
use serde_json::json;

use crate::{load, read, write};

#[tokio::test]
async fn keys_go_to_the_secret_store_and_follow_their_address() {
    let directory = temp_dir();
    let mut config = default_config();
    config.providers["openai"].api_key = Some("sk-test".to_owned());
    let path = save_config_with(
        &directory,
        &config,
        SaveOptions::default(),
        LoadEnv::default(),
    )
    .await
    .unwrap();
    assert!(!std::fs::read_to_string(&path).unwrap().contains("sk-test"));
    let loaded = load(&directory).await.unwrap();
    assert_eq!(
        loaded.providers["openai"].api_key.as_deref(),
        Some("sk-test")
    );

    let mut saved = read(&path);
    saved["providers"]["openai"]["baseUrl"] = json!("https://elsewhere.test");
    write(&directory, &saved);
    assert_eq!(
        load(&directory).await.unwrap().providers["openai"].api_key,
        None
    );
}

#[tokio::test]
async fn unknown_keys_survive_a_save() {
    let directory = temp_dir();
    write(
        &directory,
        &json!({
            "ui": { "future": true },
            "providers": { "openai": { "note": "mine", "models": { "m": { "extra": 1 } } } },
            "permissions": { "rules": [{ "action": "read", "policy": "allow", "why": "x" }] }
        }),
    );
    let mut config = load(&directory).await.unwrap();
    config.permissions.rules.insert(0, {
        let mut rule = config.permissions.rules[0].clone();
        rule.tool = Some("bash".to_owned());
        rule
    });
    let path = save_config_with(
        &directory,
        &config,
        SaveOptions::default(),
        LoadEnv::default(),
    )
    .await
    .unwrap();
    let saved = read(&path);
    assert_eq!(saved["ui"]["future"], json!(true));
    assert_eq!(saved["providers"]["openai"]["note"], json!("mine"));
    assert_eq!(
        saved["providers"]["openai"]["models"]["m"]["extra"],
        json!(1)
    );
    assert_eq!(saved["permissions"]["rules"][0].get("why"), None);
    assert_eq!(saved["permissions"]["rules"][1]["why"], json!("x"));
}

#[tokio::test]
async fn environment_overrides_are_never_saved() {
    let directory = temp_dir();
    load(&directory).await.unwrap();
    let env = LoadEnv {
        model: Some("claude-x".to_owned()),
        api_key: Some("sk-env".to_owned()),
        base_url: Some("https://env.test".to_owned()),
        ..LoadEnv::default()
    };
    let config = load_config_with(&directory, None, env.clone())
        .await
        .unwrap();
    assert_eq!(config.provider, "anthropic");
    let path = save_config_with(&directory, &config, SaveOptions::default(), env)
        .await
        .unwrap();
    let saved = read(&path);
    assert_eq!(
        (&saved["provider"], &saved["model"]),
        (&json!("openai"), &json!("gpt-5.1"))
    );
    let anthropic = &saved["providers"]["anthropic"];
    assert_eq!(anthropic["baseUrl"], json!("https://api.anthropic.com"));
    assert_eq!(anthropic["apiKeyEnv"], json!("ANTHROPIC_API_KEY"));
    assert!(!secrets_path(&directory).exists());
}

#[tokio::test]
async fn broken_files_are_not_overwritten() {
    let directory = temp_dir();
    let mut config = default_config();
    let file = directory.join("flecten.config.json");
    std::fs::write(&file, "{ broken").unwrap();
    let options = SaveOptions::default;
    let result = save_config_with(&directory, &config, options(), LoadEnv::default()).await;
    assert!(result.unwrap_err().message.starts_with("cannot parse "));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "{ broken");

    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir_all(secrets_path(&directory).parent().unwrap()).unwrap();
    std::fs::write(secrets_path(&directory), "{ broken").unwrap();
    config.providers["openai"].api_key = Some("sk".to_owned());
    let result = save_config_with(&directory, &config, options(), LoadEnv::default()).await;
    assert!(result.is_err());
    assert_eq!(
        std::fs::read_to_string(secrets_path(&directory)).unwrap(),
        "{ broken"
    );
}

#[tokio::test]
async fn mcp_secrets_stay_out_of_the_file_and_stick_to_their_command() {
    let directory = temp_dir();
    let server = json!({ "command": "run", "env": { "TOKEN": "t0p" }, "secrets": ["TOKEN"] });
    write(
        &directory,
        &json!({ "mcp": { "servers": { "a": server } } }),
    );
    let config = load(&directory).await.unwrap();
    let path = save_config_with(
        &directory,
        &config,
        SaveOptions::default(),
        LoadEnv::default(),
    )
    .await
    .unwrap();
    assert!(!std::fs::read_to_string(path).unwrap().contains("t0p"));
    assert_eq!(load(&directory).await.unwrap().mcp, config.mcp);
}

#[cfg(unix)]
#[tokio::test]
async fn a_symlinked_file_keeps_its_link_and_is_private() {
    use std::os::unix::fs::PermissionsExt;
    let directory = temp_dir();
    let real = directory.join("real.json");
    std::fs::write(&real, "{}").unwrap();
    let link = directory.join("flecten.config.json");
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let config = load(&directory).await.unwrap();
    save_config_with(
        &directory,
        &config,
        SaveOptions::default(),
        LoadEnv::default(),
    )
    .await
    .unwrap();
    assert!(link.symlink_metadata().unwrap().is_symlink());
    assert_eq!(
        std::fs::metadata(&real).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert!(std::fs::read_to_string(&real).unwrap().ends_with("}\n"));
}

#[tokio::test]
async fn keys_saved_at_the_same_time_all_stay() {
    let directory = temp_dir();
    let keep = |name: &str, value: &str| {
        let secrets = [(name.to_owned(), value.to_owned())].into_iter().collect();
        save_secrets(&directory, secrets, Vec::new())
    };
    keep("anthropic", "first").await.unwrap();
    let mut config = default_config();
    config.providers["openai"].api_key = Some("second".to_owned());
    let settings = save_config_with(
        &directory,
        &config,
        SaveOptions::default(),
        LoadEnv::default(),
    );
    let (settings, tokens, issuer) = tokio::join!(
        settings,
        keep("mcp:docs:tokens", "third"),
        keep("mcp:docs:issuer", "fourth")
    );
    settings.unwrap();
    tokens.and(issuer).unwrap();
    let names = ["anthropic", "mcp:docs:tokens", "mcp:docs:issuer"].map(str::to_owned);
    let stored = load_secrets(&directory, names.to_vec()).await;
    assert_eq!(
        names.map(|name| stored[&name].clone()),
        ["first", "third", "fourth"]
    );
    let openai = load(&directory).await.unwrap().providers["openai"]
        .api_key
        .clone();
    assert_eq!(openai.as_deref(), Some("second"));
}
