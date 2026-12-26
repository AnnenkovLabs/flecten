//! What counts as a new permission, and the lines the person reads.

use fl_browser_extensions::{added_permissions, permission_words, permissions_of};

#[test]
fn more_sites_are_something_new_and_the_words_stay_one_line_each() {
    let of = |hosts: &[&str]| permissions_of(&[], hosts);
    let many: Vec<String> = (0..10)
        .map(|at| format!("https://s{at}.invalid/*"))
        .collect();
    let hosts = |count: usize| {
        let list: Vec<&str> = many[..count].iter().map(String::as_str).collect();
        of(&list)
    };
    let (one, two, all) = (hosts(1), hosts(2), of(&["<all_urls>"]));
    assert_eq!(added_permissions(&two, &one), two);
    assert!(added_permissions(&one, &two).is_empty());
    assert_eq!(added_permissions(&all, &one), all);
    assert!(added_permissions(&one, &all).is_empty());
    assert_eq!(added_permissions(&hosts(10), &hosts(9)).len(), 1);
    let asked = [
        "webRequestBlocking",
        "declarativeNetRequest",
        "alarms",
        "constructor",
    ];
    assert_eq!(
        permission_words(&permissions_of(&asked, &["file:///*"])),
        [
            "Read and change data on files on this computer",
            "Block or change network requests",
            "Use \"constructor\""
        ]
    );
}
