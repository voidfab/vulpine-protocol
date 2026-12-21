use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;

use extension_pack::range::parse_semver;
use extension_pack::record::{check_loaded, load, FolderFiles, LoadError, PackIndexEntry};
use extension_pack::validate::{
    is_component_id, is_digest, is_inline_path, is_macho, is_pack_id, sha256_digest,
    INLINE_FILE_MAX, INLINE_PACK_MAX,
};
use extension_pack::{
    build, validate, BuildError, BuildOptions, Component, ExtensionPack, Facts, InlineFiles,
    Lookup, Mode, Range, SCHEMA, SOURCE_FILE,
};

struct SplitMix64(u64);

impl SplitMix64 {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn next_usize(&mut self, bound: usize) -> usize {
        (self.next_u64() as usize) % bound.max(1)
    }

    fn bytes(&mut self, max_len: usize) -> Vec<u8> {
        let len = self.next_usize(max_len + 1);
        let mut out = Vec::with_capacity(len);
        for _ in 0..len {
            out.push((self.next_u64() & 0xff) as u8);
        }
        out
    }

    fn adversarial_str(&mut self, max_len: usize) -> String {
        const ALPHABET: &[u8] = b"abc0129.-_/\\:\x00\r\n\t ><=,[]\"'{}$@#";
        let len = self.next_usize(max_len + 1);
        let mut s = String::with_capacity(len);
        for _ in 0..len {
            let b = ALPHABET[self.next_usize(ALPHABET.len())];
            s.push(b as char);
        }
        s
    }
}

fn minimal_valid_pack(file_name: &str, hash: String) -> ExtensionPack {
    let mut contracts = BTreeMap::new();
    contracts.insert("skill".into(), ">= 1.0, < 2".into());
    let mut files = BTreeMap::new();
    files.insert(file_name.into(), hash);
    let mut pack = ExtensionPack {
        schema: SCHEMA.into(),
        id: "formal-pack".into(),
        version: "1.0.0".into(),
        title: "Formal Pack".into(),
        summary: "Adversarial verification fixture.".into(),
        category: "skills".into(),
        publisher: "first_party".into(),
        license: "MIT".into(),
        min_gateway: "0.1.0".into(),
        targets: vec!["gateway".into()],
        requires: vec!["gateway".into()],
        contracts,
        ..ExtensionPack::default()
    };
    pack.permissions.approval = "free".into();
    pack.permissions.model_load = "ask".into();
    pack.steps.install = vec!["verify".into(), "stage".into()];
    pack.components.push(Component {
        id: "skill-one".into(),
        kind: "skill".into(),
        contract: "skill >= 1.0, < 2".into(),
        carrier: "inline".into(),
        files: Some(files),
        ..Component::default()
    });
    pack
}

struct MemFiles(BTreeMap<String, Vec<u8>>);

impl InlineFiles for MemFiles {
    fn read(&self, _: &Component, path: &str) -> Lookup {
        match self.0.get(path) {
            Some(b) => Lookup::Bytes(b.clone()),
            None => Lookup::Missing,
        }
    }
}

#[test]
fn formal_range_and_semver_invariants() {
    let mut rng = SplitMix64(0xe517_0001);
    for _ in 0..512 {
        let major = rng.next_u64() % 50;
        let minor = rng.next_u64() % 50;
        let upper = major + 1 + (rng.next_u64() % 10);
        let text = format!(">= {major}.{minor}, < {upper}");
        let range = Range::parse(&text).expect("canonical range must parse");
        assert!(range.admits((major, minor)));
        assert!(range.admits((major, minor.saturating_add(1))));
        assert!(range.admits((upper - 1, u64::MAX)));
        assert!(!range.admits((upper, 0)));
        if minor > 0 {
            assert!(!range.admits((major, minor - 1)));
        }
        if major > 0 {
            assert!(!range.admits((major - 1, u64::MAX)));
        }
        // Invalid inverted/equal bounds must be refused.
        let bad = format!(">= {major}.{minor}, < {major}");
        assert!(Range::parse(&bad).is_none());
        let patch = rng.next_u64() % 100;
        let sv = format!("{major}.{minor}.{patch}");
        assert_eq!(parse_semver(&sv), Some((major, minor, patch)));
        let fuzz = rng.adversarial_str(32);
        if let Some(r) = Range::parse(&fuzz) {
            assert!(r.upper > r.major);
        }
        let _ = parse_semver(&fuzz);
    }
}

#[test]
fn formal_identifier_path_and_digest_validators() {
    let mut rng = SplitMix64(0xe517_0002);
    for _ in 0..512 {
        let s = rng.adversarial_str(64);
        if is_pack_id(&s) {
            assert!((2..=48).contains(&s.len()));
            assert!(s.as_bytes()[0].is_ascii_lowercase());
            assert!(s
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'));
        }
        if is_component_id(&s) {
            assert!((1..=64).contains(&s.len()));
            assert!(!s.contains('/') && !s.contains('\\') && !s.starts_with('.'));
        }
        if is_inline_path(&s) {
            assert!(!s.is_empty() && s.len() <= 200);
            assert!(!s.starts_with('/') && !s.contains('\\'));
            assert!(!s.bytes().any(|b| b < 0x20 || b == 0x7f));
            assert!(s
                .split('/')
                .all(|seg| !seg.is_empty() && seg != "." && seg != ".." && !seg.starts_with('.')));
        }
        if is_digest(&s, "sha256") {
            let hex = s.strip_prefix("sha256:").expect("prefix");
            assert_eq!(hex.len(), 64);
            assert!(hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
        }
    }
    for bad in [
        "../secret",
        "a/../b",
        "/etc/passwd",
        "a\\b",
        ".hidden",
        "dir/.hidden",
        "a//b",
        "a/",
        "foo\0bar",
        "foo\nbar",
        "foo\rbar",
        "",
    ] {
        assert!(!is_inline_path(bad), "must reject {bad:?}");
    }
}

#[test]
fn formal_manifest_parsers_never_panic_on_corrupted_inputs() {
    let mut rng = SplitMix64(0xe517_0003);
    for _ in 0..512 {
        let raw = rng.bytes(512);
        let _ = ExtensionPack::from_json(&raw);
        let s = String::from_utf8_lossy(&raw);
        let _ = ExtensionPack::from_toml(&s);
        let adv = rng.adversarial_str(256);
        let _ = ExtensionPack::from_toml(&adv);
        let _ = ExtensionPack::from_json(adv.as_bytes());
    }
}

#[test]
fn formal_sha256_pin_and_macho_guards() {
    let mut rng = SplitMix64(0xe517_0004);
    let facts = Facts::with_bundled([]);
    for trial in 0..384 {
        let mut payload = rng.bytes(256);
        if payload.is_empty() {
            payload.push(b'a');
        }
        if is_macho(&payload) {
            payload[0] ^= 0x55;
        }
        let digest = sha256_digest(&payload);
        assert!(is_digest(&digest, "sha256"));
        let pack = minimal_valid_pack("SKILL.md", digest.clone());
        let mut map = BTreeMap::new();
        map.insert("SKILL.md".into(), payload.clone());
        let ok = validate(&pack, &facts, &MemFiles(map), Mode::Record);
        assert!(ok.ok(), "trial {trial}: {:?}", ok.refusal_lines());

        // Single-bit flip must always trigger file_sha256_mismatch.
        let mut flipped = payload;
        let idx = rng.next_usize(flipped.len());
        let bit = 1u8 << (rng.next_usize(8));
        flipped[idx] ^= bit;
        if is_macho(&flipped) {
            flipped[idx] ^= bit;
            let len = flipped.len();
            if len == 1 {
                flipped.push(0x01);
            } else {
                flipped[len - 1] ^= 0x01;
            }
        }
        let mut bad_map = BTreeMap::new();
        bad_map.insert("SKILL.md".into(), flipped);
        let bad = validate(&pack, &facts, &MemFiles(bad_map), Mode::Record);
        assert!(
            bad.refusals
                .iter()
                .any(|r| r.reason == "file_sha256_mismatch"),
            "trial {trial}: {:?}",
            bad.refusal_lines()
        );
    }

    // All Mach-O magic headers must be refused.
    for magic in [
        [0xfe, 0xed, 0xfa, 0xce],
        [0xfe, 0xed, 0xfa, 0xcf],
        [0xce, 0xfa, 0xed, 0xfe],
        [0xcf, 0xfa, 0xed, 0xfe],
        [0xca, 0xfe, 0xba, 0xbe],
        [0xbe, 0xba, 0xfe, 0xca],
    ] {
        assert!(is_macho(&magic));
        let pack = minimal_valid_pack("bin.dat", sha256_digest(&magic));
        let mut map = BTreeMap::new();
        map.insert("bin.dat".into(), magic.to_vec());
        let rep = validate(&pack, &facts, &MemFiles(map), Mode::Record);
        assert!(rep.refusals.iter().any(|r| r.reason == "inline_macho"));
    }
}

#[test]
fn formal_symlink_escape_traversal_and_oversized_guards() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let outside = tmp.path().join("outside");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("secret.txt"), b"top-secret").unwrap();

    // 1. Direct symlink file inside component folder.
    let pack_dir = tmp.path().join("pack-direct");
    fs::create_dir_all(pack_dir.join("skill-one")).unwrap();
    symlink(
        outside.join("secret.txt"),
        pack_dir.join("skill-one/SKILL.md"),
    )
    .unwrap();
    let files = FolderFiles {
        dir: pack_dir.clone(),
        mode: Mode::Record,
    };
    let comp = minimal_valid_pack("SKILL.md", "pending:ci".into())
        .components
        .remove(0);
    assert!(matches!(
        files.read(&comp, "SKILL.md"),
        Lookup::Unreadable(_)
    ));

    // 2. Intermediate symlink directory escape (must NOT read secret.txt!).
    let pack_sub = tmp.path().join("pack-subdir");
    fs::create_dir_all(pack_sub.join("skill-one")).unwrap();
    symlink(&outside, pack_sub.join("skill-one/sub")).unwrap();
    let files_sub = FolderFiles {
        dir: pack_sub,
        mode: Mode::Record,
    };
    assert!(matches!(
        files_sub.read(&comp, "sub/secret.txt"),
        Lookup::Unreadable(_)
    ));

    // 3. Component root itself is a symlink directory.
    let pack_root = tmp.path().join("pack-root-link");
    fs::create_dir_all(&pack_root).unwrap();
    symlink(&outside, pack_root.join("skill-one")).unwrap();
    let files_root = FolderFiles {
        dir: pack_root,
        mode: Mode::Record,
    };
    assert!(matches!(
        files_root.read(&comp, "secret.txt"),
        Lookup::Unreadable(_)
    ));

    // 4. Absolute `from` path in Source mode must be rejected by FolderFiles.
    let mut abs_comp = comp.clone();
    abs_comp.from = Some(outside.to_string_lossy().into_owned());
    let files_src = FolderFiles {
        dir: tmp.path().join("pack-abs"),
        mode: Mode::Source,
    };
    assert!(matches!(
        files_src.read(&abs_comp, "secret.txt"),
        Lookup::Unreadable(_)
    ));

    // 5. Oversized manifest (> 1 MiB) rejected cleanly by `load()`.
    let big_dir = tmp.path().join("pack-big-manifest");
    fs::create_dir_all(&big_dir).unwrap();
    let huge = vec![b' '; INLINE_FILE_MAX as usize + 64];
    fs::write(big_dir.join(SOURCE_FILE), &huge).unwrap();
    assert!(matches!(load(&big_dir), Err(LoadError::Parse(_))));

    // 6. Oversized inline file (> 1 MiB) triggers `inline_file_too_large` without OOM.
    let big_inline = tmp.path().join("pack-big-inline");
    fs::create_dir_all(big_inline.join("skill-one")).unwrap();
    let big_bytes = vec![b'x'; INLINE_FILE_MAX as usize + 1024];
    fs::write(big_inline.join("skill-one/SKILL.md"), &big_bytes).unwrap();
    let pack = minimal_valid_pack("SKILL.md", "pending:ci".into());
    let loaded = extension_pack::record::Loaded {
        dir: big_inline,
        mode: Mode::Source,
        pack,
    };
    let rep = check_loaded(&loaded, &Facts::with_bundled([]));
    assert!(rep
        .refusals
        .iter()
        .any(|r| r.reason == "inline_file_too_large"));

    // 7. Archive symlink in `build()` is ignored (not copied into out_dir), and symlink dest refused.
    let arch_dir = tmp.path().join("pack-archive-link");
    fs::create_dir_all(arch_dir.join("skill-one")).unwrap();
    fs::write(arch_dir.join("skill-one/SKILL.md"), b"# hi\n").unwrap();
    let src_toml = r#"schema = "vulpine.extension-pack.v1"
id = "arch-pack"
version = "1.0.0"
title = "Arch Pack"
summary = "Archive symlink test."
category = "tools"
publisher = "first_party"
license = "MIT"
min_gateway = "0.1.0"
targets = ["gateway"]
requires = []

[contracts]
"skill" = ">= 1.0, < 2"
"tool" = ">= 1.0, < 2"

[permissions]
capabilities = []
egress = []
fetch_hosts = []
approval = "free"
memory_peak_mb = 0
model_load = "ask"

[steps]
install = ["verify"]
enable = []
remove = []

[[component]]
id = "skill-one"
kind = "skill"
contract = "skill >= 1.0, < 2"
carrier = "inline"
files = { "SKILL.md" = "pending:ci" }

[[component]]
id = "tool-one"
kind = "tool"
contract = "tool >= 1.0, < 2"
carrier = "tool-pack"
archive = "tool-one.tar.gz"
sha256 = "pending:ci"
"#;
    fs::write(arch_dir.join(SOURCE_FILE), src_toml).unwrap();
    symlink(outside.join("secret.txt"), arch_dir.join("tool-one.tar.gz")).unwrap();
    let out_dir = tmp.path().join("arch-out");
    let built = build(
        &arch_dir,
        &Facts::with_bundled([]),
        &BuildOptions {
            out_dir: Some(out_dir.clone()),
            url_base: None,
        },
    )
    .expect("build should succeed without copying symlinked archive");
    assert!(!out_dir.join("tool-one.tar.gz").exists());
    assert!(built.pending.iter().any(|p| p == "tool-one.sha256"));

    // 8. Destination symlink inside out_dir must fail closed.
    let poison_out = tmp.path().join("poison-out");
    fs::create_dir_all(poison_out.join("skill-one")).unwrap();
    let victim = tmp.path().join("victim.txt");
    fs::write(&victim, b"untouched").unwrap();
    symlink(&victim, poison_out.join("skill-one/SKILL.md")).unwrap();
    let err = build(
        &arch_dir,
        &Facts::with_bundled([]),
        &BuildOptions {
            out_dir: Some(poison_out),
            url_base: None,
        },
    );
    assert!(matches!(err, Err(BuildError::Io(_))));
    assert_eq!(fs::read(&victim).unwrap(), b"untouched");

    // 9. Inline total overflow & cap check.
    let mut big_pack = minimal_valid_pack("a.txt", "pending:ci".into());
    big_pack.components[0]
        .files
        .as_mut()
        .unwrap()
        .insert("b.txt".into(), "pending:ci".into());
    struct HugeFiles;
    impl InlineFiles for HugeFiles {
        fn read(&self, _: &Component, _: &str) -> Lookup {
            Lookup::Bytes(vec![b'a'; (INLINE_PACK_MAX / 2 + 16) as usize])
        }
    }
    let rep = validate(
        &big_pack,
        &Facts::with_bundled([]),
        &HugeFiles,
        Mode::Source,
    );
    assert!(rep
        .refusals
        .iter()
        .any(|r| r.reason == "inline_pack_too_large"));
}

#[test]
fn formal_asset_source_and_archive_sanitization_and_index_entry() {
    let mut rng = SplitMix64(0xe517_0005);
    let facts = Facts::with_bundled([]);
    for _ in 0..256 {
        let mut pack = minimal_valid_pack("SKILL.md", "pending:ci".into());
        pack.permissions.fetch_hosts.push(String::new());
        pack.contracts.insert("tool".into(), ">= 1.0, < 2".into());
        pack.components.push(Component {
            id: "mod-a".into(),
            kind: "model".into(),
            contract: "none".into(),
            carrier: "asset".into(),
            bytes: Some(10),
            license: Some("MIT".into()),
            sources: vec![match rng.next_usize(4) {
                0 => "https://".into(),
                1 => "https://user@good.example/a".into(),
                2 => "https://good.example/a\r\nb".into(),
                _ => "http://good.example/a".into(),
            }],
            files: Some(BTreeMap::from([("w.bin".into(), "pending:ci".into())])),
            ..Component::default()
        });
        pack.components.push(Component {
            id: "tool-b".into(),
            kind: "tool".into(),
            contract: "tool >= 1.0, < 2".into(),
            carrier: "tool-pack".into(),
            archive: Some(match rng.next_usize(4) {
                0 => "..\\evil.tar.gz".into(),
                1 => "a/b.tar.gz".into(),
                2 => "bad\0.tar.gz".into(),
                _ => ".hidden.tar.gz".into(),
            }),
            sha256: Some("pending:ci".into()),
            ..Component::default()
        });
        let rep = validate(
            &pack,
            &facts,
            &extension_pack::validate::NoFiles,
            Mode::Source,
        );
        assert!(rep.refusals.iter().any(|r| r.reason == "source_form"));
        assert!(rep.refusals.iter().any(|r| r.reason == "archive"));

        // PackIndexEntry::check enforces first_party + valid id/semver/sha256.
        let id = rng.adversarial_str(24);
        let entry = PackIndexEntry {
            id: id.clone(),
            version: "1.0.0".into(),
            category: "skills".into(),
            publisher: if rng.next_u64().is_multiple_of(2) {
                "first_party".into()
            } else {
                "local".into()
            },
            title: "t".into(),
            summary: "s".into(),
            url: "u".into(),
            sha256: format!("sha256:{}", "a".repeat(64)),
            size: 1,
            min_gateway: "0.1.0".into(),
            license: "MIT".into(),
            capabilities: vec![],
            egress: vec![],
            approval: None,
        };
        let ok = entry.check().is_ok();
        assert_eq!(ok, is_pack_id(&id) && entry.publisher == "first_party");
    }
    assert!(Path::new(SOURCE_FILE).file_name().is_some());
}
