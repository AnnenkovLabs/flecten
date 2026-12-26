use fl_text::{RepetitionKind, detect_repetition};

#[test]
fn a_table_is_no_loop_and_a_stuck_word_is_one() {
    for table in [
        format!("|{}", " --- |".repeat(60)),
        format!("---{}", "+---".repeat(90)),
        format!("| Metric |{}", " Yes |".repeat(20)),
        format!("| Feature |{}", " TBD |".repeat(18)),
        format!("| Check |{}", " N/A |".repeat(18)),
        format!("| Suite |{}", " pass |".repeat(18)),
    ] {
        assert_eq!(detect_repetition(&table), None, "{table}");
    }
    let stuck = detect_repetition(&format!("stuck {}", "again ".repeat(16))).expect("a loop");
    assert_eq!(stuck.kind, RepetitionKind::Substring);
}

#[test]
fn letters_words_and_sentences_in_circles_are_named() {
    use RepetitionKind::{Character, Sentence, Substring, Word};
    let prefixed = |unit: &str, times| format!("Prefix {}", unit.repeat(times));
    let checked = "Я должен проверить этот файл перед ответом. ";
    for (text, kind) in [
        (prefixed("а", 40), Some(Character)),
        (prefixed("не-", 18), Some(Substring)),
        (prefixed("ля", 20), Some(Substring)),
        (prefixed("проверить ", 12), Some(Substring)),
        ("Wait, wait! Wait. wait? ".repeat(3), Some(Word)),
        (format!("Начало. {}", checked.repeat(4)), None),
        (format!("Начало. {}", checked.repeat(6)), Some(Sentence)),
        (
            "Check A first. Then check B next. ".repeat(6),
            Some(Sentence),
        ),
        ("| File alpha | Pass | Clean |\n".repeat(4), None),
        (
            format!(
                "# Summary\n{}\n{}\nconst items = [0, 0, 0, 0, 0, 0, 0, 0, 1, 2, 3];\nХахахаха, это нормально.",
                "-".repeat(80),
                "=".repeat(80)
            ),
            None,
        ),
    ] {
        let found = detect_repetition(&text).map(|found| found.kind);
        assert_eq!(found, kind, "{text}");
    }
}
