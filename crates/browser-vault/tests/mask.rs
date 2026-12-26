//! Passwords in the files that a browser call writes.

use std::collections::HashSet;

use fl_base::testing::temp_dir;
use fl_base::time::now_ms;
use fl_browser_vault::{Written, mask_written, password_forms};

#[tokio::test]
async fn every_form_of_a_password_is_taken_out_and_other_bytes_stay() {
    let dir = temp_dir();
    let inner = dir.join("browser/deep");
    std::fs::create_dir_all(&inner).unwrap();
    let forms = password_forms(&HashSet::from(["pass w/rd".to_owned(), "ab".to_owned()]));
    assert!(forms.is_sorted_by_key(|form| std::cmp::Reverse(form.len())));
    std::fs::write(inner.join("net.txt"), b"\xff\0 pass w/rd pass%20w%2Frd ab").unwrap();
    std::fs::write(dir.join("page.html"), "value=pass+w%2Frd").unwrap();
    let written = |file: &str| Written {
        file: Some(dir.join(file)),
        folder: dir.join("browser"),
        since: now_ms(),
    };
    mask_written(forms.clone(), written("page.html"))
        .await
        .unwrap();
    let hidden = b"\xff\0 [saved password] [saved password] ab";
    assert_eq!(std::fs::read(inner.join("net.txt")).unwrap(), hidden);
    assert_eq!(
        std::fs::read_to_string(dir.join("page.html")).unwrap(),
        "value=[saved password]"
    );
    // A file that was refused was not written.
    mask_written(forms, written("missing")).await.unwrap();
}
