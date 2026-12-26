use std::fs;

use fl_base::Abort;
use fl_move::{
    AppliedCode, ApplyCode, LandCode, PackCode, apply_code, land_code, pack_code, unland_code,
};

use crate::support::*;

#[tokio::test(flavor = "multi_thread")]
async fn code_lands_in_a_sandbox_and_comes_back_byte_for_byte() {
    let (a, b) = clones();
    let abort = Abort::new();
    let there = b.profile.join("out");
    let code = pack_code(&PackCode {
        folder: a.project.clone(),
        dir: there.clone(),
        id: move_id(),
        known: Vec::new(),
        base: None,
        abort: abort.clone(),
    })
    .await
    .unwrap();
    let input = LandCode {
        cwd: b.project.clone(),
        dir: there,
        code: code.clone(),
        chat: "s_led".into(),
        title: "A task".into(),
        sandboxes: b.sandboxes.clone(),
        abort: abort.clone(),
    };
    let landed = land_code(&input).await.unwrap();
    assert_eq!(land_code(&input).await.unwrap(), landed);
    let tree = std::path::PathBuf::from(&landed.folder);
    assert_eq!(fs::read_to_string(tree.join("new")).unwrap(), "new\n");

    // Latin-1, not UTF-8: the patch must carry the bytes.
    fs::write(tree.join("two"), b"caf\xe9\n").unwrap();
    let back = b.profile.join("back");
    let answer = pack_code(&PackCode {
        folder: tree,
        dir: back.clone(),
        id: move_id(),
        known: Vec::new(),
        base: Some(code.work.clone()),
        abort: abort.clone(),
    })
    .await
    .unwrap();
    let applied = apply_code(&ApplyCode {
        folder: a.project.clone(),
        dir: back,
        code: answer,
        base: code.work.clone(),
        abort: abort.clone(),
    })
    .await
    .unwrap();
    assert_eq!(applied, AppliedCode::Applied { files: 1 });
    assert_eq!(fs::read(a.project.join("two")).unwrap(), b"caf\xe9\n");

    // A folder that had other work keeps it.
    unland_code(&b.project, &code.work, &abort).await.unwrap();
    assert!(b.project.join("one").exists());
}
