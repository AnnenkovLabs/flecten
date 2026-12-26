use fl_exec::Vt100Screen;

fn show(output: &str, cols: u16, rows: u16) -> String {
    let mut screen = Vt100Screen::new(cols, rows, 100);
    screen.write(output);
    screen.render()
}

fn wide(output: &str) -> String {
    show(output, 40, 5)
}

#[test]
fn redrawn_lines_end_in_their_last_state() {
    assert_eq!(
        wide("progress 10%\rprogress 50%\rprogress 100%\ndone\n"),
        "progress 100%\ndone"
    );
    assert_eq!(wide("abc\rX\x1b[K"), "X");
    assert_eq!(wide("\x1b[2;3HX"), "\n  X");
    assert_eq!(wide("old\x1b[2J\x1b[Hnew"), "new");
    assert_eq!(wide("abcdef\x1b[4D\x1b[2P"), "abef");
    assert_eq!(wide("abcd\x1b[2D\x1b[2@"), "ab  cd");
    assert_eq!(wide("a\nb\nc\x1b[2;1H\x1b[L"), "a\n\nb\nc");
    assert_eq!(wide("a\nb\nc\x1b[2;1H\x1b[M"), "a\nc");
}

#[test]
fn keeps_what_leaves_the_top_up_to_the_limit() {
    assert_eq!(show("1\n2\n3\n4\n5\n6\n7", 10, 3), "1\n2\n3\n4\n5\n6\n7");
    let mut screen = Vt100Screen::new(10, 2, 3);
    screen.write("a\nb\nc\nd\ne\nf");
    assert_eq!(screen.render(), "b\nc\nd\ne\nf");
}

#[test]
fn joins_wrapped_rows() {
    assert_eq!(show("abcdefgh\nx", 5, 4), "abcdefgh\nx");
    assert_eq!(show("abcd\u{1f600}ef\n", 5, 4), "abcd\u{1f600}ef");
}

#[test]
fn the_alternate_screen_leaves_nothing() {
    assert_eq!(wide("main\n\x1b[?1049hTUI frame\x1b[?1049l"), "main");
    assert_eq!(wide("main\x1b[?1049h\n\n\n\n\n\n\nx\x1b[?1049l+"), "main+");
}

#[test]
fn text_for_the_terminal_itself_is_not_shown() {
    assert_eq!(wide("a\x1b]0;title\x07b\x1b]52;c;x\x1b\\c"), "abc");
    assert_eq!(wide("a\x1bP+q544e\x1b\\b\x1b_x\x1b\\c"), "abc");
    assert_eq!(wide("a\x1b(Bb\x1b%Gc\x1b*Bd"), "abcd");
}

#[test]
fn text_after_a_title_that_never_ends_is_shown() {
    let output = format!("\x1b]{}\nVISIBLE_AFTER_OSC\n", "x".repeat(4100));
    let shown = show(&output, 80, 24);
    assert!(shown.contains("VISIBLE_AFTER_OSC"), "{shown}");
}

#[test]
fn a_new_sequence_replaces_one_that_was_cut() {
    assert_eq!(wide("a\x1b[3\x1b[31mb\x1b\x1b[32mc"), "abc");
}

#[test]
fn sequences_with_a_prefix_do_not_move_the_cursor() {
    // Keyboard modes end in `u`, which without the prefix means going back to a saved place.
    assert_eq!(wide("abc\x1b[>1ud\x1b[<1ue\x1b[=5uf"), "abcdef");
    assert_eq!(wide("abc\x1b[2 q\x1b[!pd"), "abcd");
}

#[test]
fn huge_counts_end_at_the_edge_of_the_screen() {
    let huge = "\x1b[999999999999";
    for last in ["L", "M", "P", "@", "S", "T", "X", "A", "B", "C", "D", "H"] {
        wide(&format!("ab{huge}{last}c{huge}{last}"));
    }
    assert_eq!(wide(&format!("ab{huge}@c")), "abc");
}

#[test]
fn a_sequence_may_be_split() {
    let mut screen = Vt100Screen::new(20, 2, 0);
    for piece in ["ab", "\x1b", "[", "1", "D", "c"] {
        screen.write(piece);
    }
    assert_eq!(screen.render(), "ac");
}

#[test]
fn growing_keeps_both_screens_whole() {
    let mut screen = Vt100Screen::new(10, 2, 10);
    screen.write("one\n\x1b[?1049hvim");
    screen.resize(20, 5);
    screen.write("\x1b[5;1Hlow\x1b[?1049l");
    screen.write("two\nthree\nfour\nfive");
    assert_eq!(screen.render(), "one\ntwo\nthree\nfour\nfive");
    screen.write("\x1b[5;15Hend");
    assert_eq!(screen.render(), "one\ntwo\nthree\nfour\nfive          end");
}

#[test]
fn shrinking_keeps_the_lines_around_the_cursor() {
    let mut screen = Vt100Screen::new(10, 4, 10);
    screen.write("abcdef\nb\nc\ndddddd");
    screen.resize(3, 2);
    screen.write("\rx");
    assert_eq!(screen.render(), "abcdef\nb\nc\nxdd");
}
