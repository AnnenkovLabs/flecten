use fl_text::estimate_tokens;

#[test]
fn estimates_stay_stable() {
    let repeated = "const value = compute(input);\n".repeat(400);
    for (text, tokens, confidence) in [
        ("", 0, 1.0),
        ("short", 2, 0.46),
        (
            "Hello, world! This is plain prose with 12345 digits.",
            14,
            0.59,
        ),
        ("Привет, мир! Это русский текст с числом 42.", 17, 0.58),
        (r#"{"name":"flecten","list":[1,2,3]}"#, 15, 0.64),
        ("東京は日本の首都です。 emoji 😀👍🏽 mixed", 16, 0.6),
        (repeated.as_str(), 4167, 0.93),
    ] {
        let got = estimate_tokens(text, 4.0);
        assert_eq!(
            (got.tokens, got.confidence),
            (tokens, confidence),
            "{text:.40}"
        );
    }
}
