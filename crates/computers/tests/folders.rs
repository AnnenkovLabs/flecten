use fl_base::testing::temp_dir;
use fl_computers::{folders, ssh_hosts};

#[tokio::test]
async fn folders_are_listed_without_files_and_dot_names() {
    let dir = temp_dir();
    std::fs::create_dir_all(dir.join("b/.git")).unwrap();
    std::fs::create_dir_all(dir.join("a")).unwrap();
    std::fs::create_dir_all(dir.join(".hidden")).unwrap();
    std::fs::write(dir.join("file"), "x").unwrap();
    let listed = folders(Some(dir.to_path_buf())).await.unwrap();
    let names: Vec<_> = listed
        .folders
        .iter()
        .map(|folder| (folder.name.as_str(), folder.repository))
        .collect();
    assert_eq!(names, [("a", false), ("b", true)]);
    let error = folders(Some("relative".into())).await.unwrap_err();
    assert_eq!(error.message, "Cannot read the folder.");
}

#[tokio::test]
async fn ssh_hosts_follow_includes_and_skip_patterns() {
    let dir = temp_dir();
    std::fs::create_dir_all(dir.join("more")).unwrap();
    std::fs::write(
        dir.join("config"),
        "Include more/*\nHost studio *.lan !x # note\n",
    )
    .unwrap();
    std::fs::write(dir.join("more/one"), "host=attic\n").unwrap();
    let names = ssh_hosts(Some(dir.join("config"))).await;
    assert_eq!(names, ["attic", "studio"]);
}
