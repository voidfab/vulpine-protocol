//! The parts of `vulpine tool verify` that need no signed pack: headers, room, codesign output.

use super::*;

fn macho(magic: [u8; 4], cpu: u32) -> Vec<u8> {
    let mut v = magic.to_vec();
    v.extend_from_slice(&cpu.to_le_bytes());
    v.resize(32, 0);
    v
}

#[test]
fn pack_macho_arches_reads_thin_fat_and_not_java() {
    assert_eq!(
        macho_arches(&macho([0xcf, 0xfa, 0xed, 0xfe], 0x0100_000c)),
        Some(vec!["arm64"])
    );
    assert_eq!(
        macho_arches(&macho([0xcf, 0xfa, 0xed, 0xfe], 0x0100_0007)),
        Some(vec!["x86_64"])
    );
    let mut fat = vec![0xca, 0xfe, 0xba, 0xbe, 0, 0, 0, 2];
    for cpu in [0x0100_0007u32, 0x0100_000c] {
        fat.extend_from_slice(&cpu.to_be_bytes());
        fat.extend_from_slice(&[0u8; 16]);
    }
    assert_eq!(macho_arches(&fat), Some(vec!["x86_64", "arm64"]));
    // A Java class file: cafebabe, then minor 0 major 65.
    assert_eq!(macho_arches(&[0xca, 0xfe, 0xba, 0xbe, 0, 0, 0, 65]), None);
    assert_eq!(macho_arches(b"#!/bin/sh\n"), None);
}

#[test]
fn pack_an_archive_that_unpacks_to_too_much_is_refused_by_its_headers() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("big.tar.gz");
    let entry = |path: &str| ustar::Entry {
        path: path.into(),
        mode: 0o644,
        bytes: vec![0; 700],
    };
    ustar::write_all(&path, &[entry("golden/a.json"), entry("golden/b.json")]).unwrap();
    let file = File::open(&path).unwrap();
    let refused = |most: u64| match read_open_archive(&file, most) {
        Err(ArchiveError::Finding(f)) => (f.reason, f.detail),
        other => panic!("{other:?}"),
    };
    let (reason, detail) = refused(1_399);
    assert_eq!(reason, "archive_invalid");
    assert!(detail.contains("once unpacked"), "{detail}");
    // The same open file, read again from its start: whole, it is refused for the pack.json it lacks.
    assert_eq!(refused(1_400).0, "pack_json_invalid");
}

#[test]
fn pack_the_scratch_folder_needs_room_and_says_what_is_missing() {
    assert!(scratch_has_room(10, Ok(10 + SCRATCH_MARGIN)).is_ok());
    let full = scratch_has_room(10, Ok(9 + SCRATCH_MARGIN)).unwrap_err();
    assert_eq!(full.reason, "scratch_unwritable");
    let unread = scratch_has_room(10, Err(std::io::Error::other("no such volume")));
    assert!(unread.unwrap_err().detail.contains("no such volume"));
}

#[test]
fn pack_codesign_output_parse() {
    let out =
        "Executable=/x/bin/t\nCodeDirectory v=20500 size=1 flags=0x10000(runtime) hashes=1+7\n\
               TeamIdentifier=JJN98M2477\n";
    assert_eq!(parse_codesign(out), (Some("JJN98M2477".into()), true));
    let adhoc = "CodeDirectory v=20400 size=1 flags=0x2(adhoc) hashes=1\nTeamIdentifier=not set\n";
    assert_eq!(parse_codesign(adhoc), (Some("not set".into()), false));
}

#[test]
fn pack_signing_targets_fold_bundles() {
    assert_eq!(
        signing_targets(&[
            "Foo.app/Contents/MacOS/foo",
            "Foo.app/Contents/Frameworks/x",
            "bin/t"
        ]),
        ["Foo.app", "bin/t"]
    );
}
