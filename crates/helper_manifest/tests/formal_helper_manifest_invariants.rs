use vulpine_helper_manifest::{
    guide_named, is_local_file, parse, render, requested, self_check, Answer, Embedded, Renamed,
    HEADER, MANIFEST_FILE,
};

struct SplitMix64(u64);

impl SplitMix64 {
    fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn range(&mut self, bound: usize) -> usize {
        (self.next_u64() as usize) % bound
    }
}

fn gen_payload(rng: &mut SplitMix64) -> String {
    let chunks = [
        "line = 1\n",
        "#:vulpine-manifest fake tool.toml 5\nhello\n",
        "café 🚀 日本語\n",
        "",
        "\r\n\t\"quoted\" # comment\n",
        "\x01\x02binary-ctrl",
    ];
    let n = rng.range(6);
    let mut s = String::new();
    for _ in 0..n {
        s.push_str(chunks[rng.range(chunks.len())]);
    }
    s
}

#[test]
fn formal_stream_round_trip_with_embedded_fake_headers_and_utf8() {
    let mut rng = SplitMix64::new(0x484d_0001);
    for trial in 0..512 {
        let count = 1 + rng.range(4);
        let mut tools_owned = Vec::new();
        for i in 0..count {
            let tool = format!("tool_{trial}_{i}");
            let manifest = gen_payload(&mut rng);
            let guide = if rng.range(2) == 0 {
                Some((format!("guide_{i}.md"), gen_payload(&mut rng)))
            } else {
                None
            };
            tools_owned.push((tool, manifest, guide));
        }

        let mut stream = String::new();
        for (tool, manifest, guide) in &tools_owned {
            stream.push_str(&format!(
                "{HEADER}{tool} {MANIFEST_FILE} {}\n{manifest}\n",
                manifest.len()
            ));
            if let Some((gfile, gtext)) = guide {
                stream.push_str(&format!(
                    "{HEADER}{tool} {gfile} {}\n{gtext}\n",
                    gtext.len()
                ));
            }
        }
        let Ok(Answer::Stream(segments)) = parse(&stream) else {
            panic!("trial {trial}: valid stream rejected");
        };
        let mut idx = 0;
        for (tool, manifest, guide) in &tools_owned {
            assert_eq!(
                (
                    &segments[idx].tool,
                    &segments[idx].file,
                    &segments[idx].text
                ),
                (tool, &MANIFEST_FILE.to_string(), manifest)
            );
            idx += 1;
            if let Some((gfile, gtext)) = guide {
                assert_eq!(
                    (
                        &segments[idx].tool,
                        &segments[idx].file,
                        &segments[idx].text
                    ),
                    (tool, gfile, gtext)
                );
                idx += 1;
            }
        }
        assert_eq!(idx, segments.len());
    }

    // Verify `render` matches `parse` directly for Embedded slices.
    let e = [Embedded {
        tool: "alpha",
        manifest: "name = \"alpha\"\nguide = \"g.md\"\n",
        guide: Some(("g.md", "#:vulpine-manifest spoof tool.toml 1\nx\n")),
    }];
    let rendered = render(&e);
    let Ok(Answer::Stream(segs)) = parse(&rendered) else {
        panic!("render output must parse");
    };
    assert_eq!(segs.len(), 2);
    assert_eq!(segs[1].text, e[0].guide.unwrap().1);
}

#[test]
fn formal_traversal_framing_and_utf8_boundary_refusal() {
    let mut rng = SplitMix64::new(0x484d_0002);
    let bad_names = [
        "",
        ".",
        "..",
        "../evil",
        "../../etc/passwd",
        ".hidden",
        "a/b",
        "a\\b",
        "a\0b",
        "a\tb",
        "a\rb",
        "a\x1bb",
        "a\x7fb",
    ];
    for name in bad_names {
        assert!(!is_local_file(name), "accepted bad local name: {name:?}");
        let bad_tool = format!("{HEADER}{name} {MANIFEST_FILE} 1\nx\n");
        assert!(
            parse(&bad_tool).is_err(),
            "accepted traversal tool: {name:?}"
        );
        let bad_file = format!("{HEADER}good {name} 1\nx\n");
        assert!(
            parse(&bad_file).is_err(),
            "accepted traversal file: {name:?}"
        );
    }

    let bad_streams = [
        format!("{HEADER}a {MANIFEST_FILE} +1\nx\n"),
        format!("{HEADER}a {MANIFEST_FILE} -1\nx\n"),
        format!("{HEADER}a {MANIFEST_FILE} 18446744073709551615\nx\n"),
        format!("{HEADER}a {MANIFEST_FILE} 99999999999999999999999\nx\n"),
        format!("{HEADER}a {MANIFEST_FILE} 1\r\nx\n"),
        format!("{HEADER}a {MANIFEST_FILE} 1\nx"),
        format!("{HEADER}a {MANIFEST_FILE} 1\n"),
        format!("{HEADER}a {MANIFEST_FILE} 2\n🚀\n"), // mid-UTF8 char boundary (🚀 is 4 bytes)
        format!("{HEADER}a {MANIFEST_FILE} 1\n🚀\n"), // mid-UTF8 char boundary
        format!("{HEADER}a {MANIFEST_FILE} 3\n🚀\n"), // mid-UTF8 char boundary
        format!("{HEADER}a {MANIFEST_FILE} 1 extra\nx\n"),
        format!("{HEADER}a guide.md 1\nx\n{HEADER}a {MANIFEST_FILE} 1\nx\n"),
        format!("{HEADER}a {MANIFEST_FILE} 1\nx\n{HEADER}a {MANIFEST_FILE} 1\ny\n"),
        format!("{HEADER}a {MANIFEST_FILE} 1\nx\ntrailing garbage\n"),
    ];
    for s in &bad_streams {
        assert!(parse(s).is_err(), "malformed stream accepted: {s:?}");
    }

    // Randomized fuzzing of corrupted headers never panics
    let alphabet = [
        "#:vulpine-manifest ",
        "tool ",
        "../bad ",
        "tool.toml ",
        "0",
        "1",
        "+2",
        "99999",
        "\n",
        "\r",
        "🚀",
        "é",
        " ",
        "x",
    ];
    for _ in 0..512 {
        let mut s = String::from(HEADER);
        for _ in 0..(1 + rng.range(12)) {
            s.push_str(alphabet[rng.range(alphabet.len())]);
        }
        let _ = parse(&s);
    }
}

#[test]
fn formal_guide_named_self_check_and_renamed_invariants() {
    let mut rng = SplitMix64::new(0x484d_0003);
    assert_eq!(guide_named("guide = \"ok.md\"\n"), Some("ok.md".into()));
    assert_eq!(
        guide_named("guide = \"ok.md\" # note\n"),
        Some("ok.md".into())
    );
    for bad in [
        "guide = \"\"\n",
        "guide = \"unclosed\n",
        "guide = 123\n",
        "guide = true\n",
        "guide = \"a.md\" extra\n",
        "guide = \"a\"\"b\"\n",
        "[section]\nguide = \"ok.md\"\n",
        "# guide = \"ok.md\"\n",
    ] {
        assert_eq!(guide_named(bad), None, "bad guide accepted: {bad:?}");
    }

    let bad_tool_embed = [Embedded {
        tool: "../evil",
        manifest: "name = \"x\"\n",
        guide: None,
    }];
    assert!(self_check(&bad_tool_embed).is_err());

    let bad_guide_embed = [Embedded {
        tool: "good",
        manifest: "guide = \"../evil.md\"\n",
        guide: Some(("../evil.md", "hi")),
    }];
    assert!(self_check(&bad_guide_embed).is_err());

    assert!(requested(&["--vulpine-manifest"]));
    assert!(!requested(&["--vulpine-manifest", "--extra"]));
    assert!(!requested(&["--vulpine-manifest=1"]));

    let r = Renamed::new("vulpine-room", "roomctl");
    for _ in 0..256 {
        let prefix = format!("/dir{}/sub{}", rng.range(50), rng.range(50));
        assert!(r.started_by_old_name(&format!("{prefix}/roomctl")));
        assert!(!r.started_by_old_name(&format!("{prefix}/vulpine-room")));
        assert!(!r.started_by_old_name(&format!("{prefix}/roomctl/vulpine-room")));
        assert!(!r.started_by_old_name(&format!("{prefix}/roomctl.bak")));
    }
    assert!(!r.started_by_old_name(""));
    assert!(!r.started_by_old_name("/"));
    assert!(!r.started_by_old_name(".."));
}

#[test]
fn formal_fv116_case_collision_bounds_and_bidi_invariants() {
    use vulpine_helper_manifest::{MAX_LOCAL_NAME_BYTES, MAX_SEGMENTS, MAX_STREAM_BYTES};

    let mut rng = SplitMix64::new(0x484d_1160);

    // 1. Bidi, invisible, colon, and >255-byte names fail closed in is_local_file and parse.
    let bad_extra = [
        "a:b".to_string(),
        "tool\u{202e}txt".to_string(),
        "tool\u{200b}x".to_string(),
        "tool\u{feff}x".to_string(),
        "tool\u{2028}x".to_string(),
        "x".repeat(MAX_LOCAL_NAME_BYTES + 1),
    ];
    for name in &bad_extra {
        assert!(!is_local_file(name), "accepted bad name: {name:?}");
        let s = format!("{HEADER}{name} {MANIFEST_FILE} 1\nx\n");
        assert!(parse(&s).is_err(), "parse accepted bad name: {name:?}");
    }

    // 2. Case-colliding tool/file names fail closed in parse and self_check (APFS protection).
    for trial in 0..256 {
        let base = format!("alpha{trial}");
        let upper = format!("ALPHA{trial}");
        let dup_tool_stream =
            format!("{HEADER}{base} {MANIFEST_FILE} 1\na\n{HEADER}{upper} {MANIFEST_FILE} 1\nb\n");
        assert!(
            parse(&dup_tool_stream).is_err(),
            "trial {trial}: case-colliding tools must be refused"
        );

        let g_lo = format!("guide{trial}.md");
        let g_hi = format!("GUIDE{trial}.MD");
        let dup_file_stream = format!(
            "{HEADER}{base} {MANIFEST_FILE} 1\na\n{HEADER}{base} {g_lo} 1\nb\n{HEADER}{base} {g_hi} 1\nc\n"
        );
        assert!(
            parse(&dup_file_stream).is_err(),
            "trial {trial}: case-colliding files must be refused"
        );

        // Self-check refuses case-colliding tool entries.
        let collide = [
            Embedded {
                tool: "mytool",
                manifest: "name = \"mytool\"\n",
                guide: None,
            },
            Embedded {
                tool: "MyTool",
                manifest: "name = \"MyTool\"\n",
                guide: None,
            },
        ];
        assert!(self_check(&collide).is_err());

        // Duplicate top-level guide key in manifest fails closed.
        let dup_guide = format!(
            "guide = \"g{}.md\"\nguide = \"h{}.md\"\n",
            rng.range(100),
            rng.range(100)
        );
        assert_eq!(guide_named(&dup_guide), None);
    }

    // 3. Segment count cap and stream byte cap fail closed.
    let mut too_many = String::new();
    for i in 0..=MAX_SEGMENTS {
        too_many.push_str(&format!("{HEADER}t{i} {MANIFEST_FILE} 0\n\n"));
    }
    assert!(parse(&too_many).is_err());

    let huge = "a".repeat(MAX_STREAM_BYTES + 1);
    assert!(parse(&huge).is_err());
}
