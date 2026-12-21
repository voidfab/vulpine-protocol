use std::fs;
use std::os::unix::fs::symlink;
use std::time::{SystemTime, UNIX_EPOCH};

use extension_pack::manifest::{Component, ExtensionPack};
use extension_pack::record::{build, BuildError, BuildOptions, FolderFiles};
use extension_pack::validate::{is_macho, validate, Facts, Mode};

fn fresh_dir(tag: &str) -> std::path::PathBuf {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("fv113-ext-{tag}-{}-{nonce}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn fv113_fat64_macho_magic_detected() {
    assert!(is_macho(&[0xca, 0xfe, 0xba, 0xbf, 0x00]));
    assert!(is_macho(&[0xbf, 0xba, 0xfe, 0xca, 0x00]));
}

#[test]
fn fv113_invalid_component_id_cannot_probe_outside_folder() {
    let root = fresh_dir("probe");
    let pack_dir = root.join("pack");
    fs::create_dir_all(&pack_dir).unwrap();
    fs::write(root.join("secret.txt"), b"secret").unwrap();

    let pack: ExtensionPack = ExtensionPack::from_toml(
        r#"
schema = "vulpine.extension-pack.v1"
id = "demo-pack"
version = "0.1.0"
category = "skills"
publisher = "local"
title = "Demo"
summary = "Demo pack"
license = "MIT"
min_gateway = "0.1.0"
targets = ["gateway"]
requires = []

[contracts]
"skill" = ">= 1.0, < 2"

[permissions]
capabilities = []
egress = []
fetch_hosts = []
approval = "free"
memory_peak_mb = 0
model_load = "ask"

[steps]
install = ["verify", "stage", "register_disabled"]
enable = []
remove = ["drain", "retire"]

[[component]]
id = ".."
kind = "skill"
contract = "skill >= 1.0, < 2"
carrier = "inline"
[component.files]
"secret.txt" = "sha256:0000000000000000000000000000000000000000000000000000000000000000"
"#,
    )
    .unwrap();
    let files = FolderFiles {
        dir: pack_dir,
        mode: Mode::Record,
    };
    let report = validate(&pack, &Facts::default(), &files, Mode::Record);
    assert!(!report.ok());
    assert!(report.refusals.iter().any(|r| r.reason == "component_id"));
    assert!(
        !report
            .refusals
            .iter()
            .any(|r| r.reason == "file_sha256_mismatch"),
        "should never have probed outside file: {:?}",
        report.refusals
    );
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn fv113_build_refuses_symlinked_out_component_dir() {
    let root = fresh_dir("outlink");
    let src = root.join("src");
    let out = root.join("out");
    let outside = root.join("outside");
    fs::create_dir_all(src.join("my-skill")).unwrap();
    fs::create_dir_all(&out).unwrap();
    fs::create_dir_all(&outside).unwrap();
    fs::write(src.join("my-skill/SKILL.md"), b"# demo\n").unwrap();
    fs::write(
        src.join("extension-pack.toml"),
        r#"
schema = "vulpine.extension-pack.v1"
id = "demo-pack"
version = "0.1.0"
category = "skills"
publisher = "local"
title = "Demo"
summary = "Demo pack"
license = "MIT"
min_gateway = "0.1.0"
targets = ["gateway"]
requires = []

[contracts]
"skill" = ">= 1.0, < 2"

[permissions]
capabilities = []
egress = []
fetch_hosts = []
approval = "free"
memory_peak_mb = 0
model_load = "ask"

[steps]
install = ["verify", "stage", "register_disabled"]
enable = []
remove = ["drain", "retire"]

[[component]]
id = "my-skill"
kind = "skill"
contract = "skill >= 1.0, < 2"
carrier = "inline"
[component.files]
"SKILL.md" = "pending:ci"
"#,
    )
    .unwrap();
    symlink(&outside, out.join("my-skill")).unwrap();
    let err = build(
        &src,
        &Facts::default(),
        &BuildOptions {
            out_dir: Some(out),
            url_base: None,
        },
    );
    assert!(
        matches!(err, Err(BuildError::Io(_))),
        "expected Io refusal, got {err:?}"
    );
    assert!(!outside.join("SKILL.md").exists());
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn fv113_component_type_compiles() {
    let _ = std::mem::size_of::<Component>();
}

#[test]
fn fv113_fifo_manifest_inline_and_symlinked_out_dir_fail_closed() {
    use extension_pack::record::{bundled_ids_from_repo, load, LoadError};
    use std::process::Command;
    use std::time::{Duration, Instant};

    let root = fresh_dir("fifo-out");

    // 1. FIFO manifest must be refused immediately without blocking.
    let fifo_manifest = root.join("extension-pack.toml");
    assert!(Command::new("mkfifo")
        .arg(&fifo_manifest)
        .status()
        .unwrap()
        .success());
    let start = Instant::now();
    assert!(matches!(load(&fifo_manifest), Err(LoadError::Io(_))));
    assert!(start.elapsed() < Duration::from_secs(2));

    // 2. FIFO inline file must be refused as file_unreadable without blocking.
    let pack_dir = root.join("pack");
    fs::create_dir_all(pack_dir.join("my-skill")).unwrap();
    assert!(Command::new("mkfifo")
        .arg(pack_dir.join("my-skill/SKILL.md"))
        .status()
        .unwrap()
        .success());
    let manifest_text = r#"
schema = "vulpine.extension-pack.v1"
id = "demo-pack"
version = "0.1.0"
category = "skills"
publisher = "local"
title = "Demo"
summary = "Demo pack"
license = "MIT"
min_gateway = "0.1.0"
targets = ["gateway"]
requires = []

[contracts]
"skill" = ">= 1.0, < 2"

[permissions]
capabilities = []
egress = []
fetch_hosts = []
approval = "free"
memory_peak_mb = 0
model_load = "ask"

[steps]
install = ["verify", "stage", "register_disabled"]
enable = []
remove = ["drain", "retire"]

[[component]]
id = "my-skill"
kind = "skill"
contract = "skill >= 1.0, < 2"
carrier = "inline"
[component.files]
"SKILL.md" = "pending:ci"
"#;
    let pack = ExtensionPack::from_toml(manifest_text).unwrap();
    let start = Instant::now();
    let report = validate(
        &pack,
        &Facts::default(),
        &FolderFiles {
            dir: pack_dir.clone(),
            mode: Mode::Source,
        },
        Mode::Source,
    );
    assert!(start.elapsed() < Duration::from_secs(2));
    assert!(report
        .refusals
        .iter()
        .any(|r| r.reason == "file_unreadable"));

    // 3. Symlinked out_dir root in build() must be refused.
    fs::remove_file(pack_dir.join("my-skill/SKILL.md")).unwrap();
    fs::write(pack_dir.join("my-skill/SKILL.md"), b"# ok\n").unwrap();
    fs::write(pack_dir.join("extension-pack.toml"), manifest_text).unwrap();
    let outside = root.join("outside");
    fs::create_dir_all(&outside).unwrap();
    let out_link = root.join("out-link");
    symlink(&outside, &out_link).unwrap();
    assert!(matches!(
        build(
            &pack_dir,
            &Facts::default(),
            &BuildOptions {
                out_dir: Some(out_link),
                url_base: None,
            },
        ),
        Err(BuildError::Io(_))
    ));
    assert!(!outside.join("extension-pack.json").exists());

    // 4. Symlinked/FIFO catalog index in bundled_ids_from_repo returns None without hanging.
    let fake_repo = root.join("repo");
    fs::create_dir_all(fake_repo.join("tools/catalog")).unwrap();
    assert!(Command::new("mkfifo")
        .arg(fake_repo.join("tools/catalog/index.json"))
        .status()
        .unwrap()
        .success());
    let start = Instant::now();
    assert!(bundled_ids_from_repo(&fake_repo).is_none());
    assert!(start.elapsed() < Duration::from_secs(2));

    let _ = fs::remove_dir_all(&root);
}
