// Regression tests for emoji-presentation width: a base char + U+FE0F
// (VS16) is two columns, but vt100 stored it as one narrow cell, shifting
// every column after it. A child that positions absolutely then repaints
// into the wrong cells, leaving residue from the previous frame on screen.
//
// The first two tests come from Junyi Hou's fix (doy/vt100-rust#32). The
// chunk-boundary test is new: it locks in the property that makes this
// model correct under a real PTY, where a base char and its variation
// selector routinely arrive in two different read() results.

fn cells(parser: &vt100_psmux::Parser, n: u16) -> Vec<(String, bool, bool)> {
    let screen = parser.screen();
    (0..n)
        .map(|col| {
            let c = screen.cell(0, col).unwrap();
            (
                c.contents().to_string(),
                c.is_wide(),
                c.is_wide_continuation(),
            )
        })
        .collect()
}

#[test]
fn vs16_emoji_occupies_two_columns() {
    let mut parser = vt100_psmux::Parser::new(1, 20, 0);
    parser.process("A\u{2764}\u{FE0F}B".as_bytes());

    let c = cells(&parser, 5);
    assert_eq!(c[0], ("A".into(), false, false), "col0 = A");
    assert_eq!(
        c[1],
        ("\u{2764}\u{FE0F}".into(), true, false),
        "col1 = heart and must be WIDE"
    );
    assert_eq!(
        c[2],
        (String::new(), false, true),
        "col2 must be a wide continuation"
    );
    assert_eq!(c[3], ("B".into(), false, false), "col3 = B (not shifted)");
    assert_eq!(parser.screen().cursor_position(), (0, 4));
}

#[test]
fn vs16_promotion_over_existing_wide_char_does_not_orphan_continuation() {
    let mut parser = vt100_psmux::Parser::new(1, 6, 0);
    parser.process("a\u{4E2D}".as_bytes());
    // Move the cursor back to col0 and write a text-presentation base + VS16.
    // The base lands on col0; its continuation lands on col1, which is the
    // first half of the CJK char — so promotion must also clear that char's
    // now-stranded continuation at col2 instead of leaving it orphaned.
    parser.process(b"\x1b[1;1H");
    parser.process("\u{2764}\u{FE0F}".as_bytes());

    let c = cells(&parser, 4);
    assert_eq!(
        c[0],
        ("\u{2764}\u{FE0F}".into(), true, false),
        "col0 = heart wide"
    );
    assert!(c[1].2, "col1 = heart continuation");
    assert!(
        !c[2].2,
        "col2 (the clobbered CJK continuation) must be cleared, not orphaned"
    );
}

#[test]
fn vs16_promotion_survives_a_chunk_boundary() {
    // The promotion is applied to the cell already sitting in the grid, so it
    // does not depend on the base char and the selector arriving together.
    // Terminal models that instead buffer a pending grapheme per parser call
    // get this wrong whenever a PTY read happens to split the pair.
    let splits: &[&[&[u8]]] = &[
        &[b"\xe2\x9d\xa4\xef\xb8\x8fZ"],           // one chunk
        &[b"\xe2\x9d\xa4", b"\xef\xb8\x8fZ"],      // split before the selector
        &[b"\xe2\x9d\xa4", b"\xef\xb8\x8f", b"Z"], // selector alone
        &[b"\xe2\x9d", b"\xa4\xef\xb8\x8fZ"],      // split mid-UTF-8
    ];
    for (i, chunks) in splits.iter().enumerate() {
        let mut parser = vt100_psmux::Parser::new(1, 20, 0);
        for chunk in *chunks {
            parser.process(chunk);
        }
        let c = cells(&parser, 3);
        assert!(c[0].1, "split {i}: col0 must be wide");
        assert!(c[1].2, "split {i}: col1 must be a wide continuation");
        assert_eq!(c[2].0, "Z", "split {i}: Z must land on col2");
    }
}

#[test]
fn shrinking_through_a_wide_char_then_erasing_does_not_panic() {
    // Shrinking past a wide char's continuation leaves the last cell flagged
    // wide with nothing after it; the next erase-in-line then walked off the
    // end of the row (doy/vt100-rust#28) and, in a one-column row, underflowed
    // the logical-last-column arithmetic.
    let mut parser = vt100_psmux::Parser::new(2, 4, 0);
    parser.process("\u{4F60}".as_bytes());
    parser.screen_mut().set_size(2, 1);
    parser.process(b"\x1b[K");

    let cell = parser.screen().cell(0, 0).unwrap();
    assert!(!cell.is_wide(), "the orphaned wide flag must be cleared");
}
