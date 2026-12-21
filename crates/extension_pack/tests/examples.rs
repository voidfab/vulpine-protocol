//! (packs), the slice's first RED: design §4's three manifests and 's ten tampered variants,
//! with the same refusal words, in the same order, as the prototype printed
//! (the prototype leaves the tree with this slice).
//!
//! The fixtures are the design's examples verbatim except each inline file's sha256: the design hashed today's repo
//! files (which change weekly), the fixtures hash a stand-in (`<component>/<path> stand-in\n`) so the parity does not
//! break when someone edits fox9-report. The bundled catalog is a fixed set of ids the prototype read from the repo.

use std::collections::BTreeMap;

use extension_pack::record::bundled_ids_from_repo;
use extension_pack::{validate, Component, ExtensionPack, Facts, InlineFiles, Lookup, Mode};

const HOUSE_VOICE: &str = include_str!("fixtures/house-voice.toml");
const BYO_STT: &str = include_str!("fixtures/byo-stt-mynah.toml");
const HERDR_OPS: &str = include_str!("fixtures/herdr-ops.toml");

/// Stand-in bytes for every inline file the fixtures list.
struct StandIns;

impl InlineFiles for StandIns {
    fn read(&self, c: &Component, path: &str) -> Lookup {
        Lookup::Bytes(format!("{}/{path} stand-in\n", c.id).into_bytes())
    }
}

fn facts() -> Facts {
    Facts::with_bundled(
        [
            "operator",
            "vulpi-operator",
            "vulpine-agent-guard",
            "vulpine-approval",
            "vulpine-report",
            "vulpine-todo-list",
            "mcp",
            "vulpine-tools",
            "sources",
            "mynah-nemotron",
            "preowned-speech",
            "qwentts-cpp-server",
            "speech-cpp-realtime",
            "wyoming-kokoro",
            "xn-ptts",
            "session-log",
        ]
        .map(String::from),
    )
}

fn parse(text: &str) -> ExtensionPack {
    ExtensionPack::from_toml(text).expect("fixture parses")
}

fn examples() -> BTreeMap<&'static str, ExtensionPack> {
    BTreeMap::from([
        ("house-voice", parse(HOUSE_VOICE)),
        ("byo-stt-mynah", parse(BYO_STT)),
        ("herdr-ops", parse(HERDR_OPS)),
    ])
}

#[test]
fn examples_pass_and_house_voice_is_held() {
    for (id, pack) in examples() {
        let report = validate(&pack, &facts(), &StandIns, Mode::Source);
        assert_eq!(report.refusal_lines(), Vec::<String>::new(), "{id}");
        let held: Vec<String> = report.held.iter().map(ToString::to_string).collect();
        let want: Vec<&str> = if id == "house-voice" {
            vec!["house-voice-profile: contract_unsupported (voice-profile-manifest not opened in this build)"]
        } else {
            vec![]
        };
        assert_eq!(held, want, "{id}");
    }
}

#[test]
fn first_party_components_in_the_bundle_are_noted_not_refused() {
    let pack = &examples()["herdr-ops"];
    let report = validate(pack, &facts(), &StandIns, Mode::Source);
    let noted = report
        .notes
        .iter()
        .filter(|n| n.contains("also in today's bundled catalog"))
        .count();
    assert_eq!(noted, 3);
    assert!(report
        .notes
        .contains(&"pick-up-work/SKILL.md: sha256 matches".to_string()));
}

type Mutate = fn(&mut ExtensionPack);

/// The prototype's ten mutations, each with the refusals it printed.
fn mutations() -> Vec<(&'static str, &'static str, Mutate, Vec<&'static str>)> {
    vec![
        (
            "flipped_inline_hash",
            "herdr-ops",
            (|q| {
                let files = q.components[0].files.as_mut().unwrap();
                files.insert("index.ts".into(), format!("sha256:{}", "0".repeat(64)));
            }) as Mutate,
            vec!["file_sha256_mismatch:vulpine-report/index.ts"],
        ),
        (
            "unknown_kind",
            "herdr-ops",
            |q| q.components[0].kind = "dylib".into(),
            vec!["kind_unknown:vulpine-report"],
        ),
        (
            "script_step",
            "byo-stt-mynah",
            |q| q.steps.install.push("run_script".into()),
            vec!["step_not_allowed:install:run_script"],
        ),
        (
            "audio_in_not_local",
            "byo-stt-mynah",
            |q| q.components[0].local_only = None,
            vec!["audio_in_not_local_only:mynah-nemotron"],
        ),
        (
            "pi_extension_local",
            "herdr-ops",
            |q| q.publisher = "local".into(),
            vec![
                "id_collision:vulpine-report",
                "pi_extension_in_local_pack:vulpine-report",
                "id_collision:vulpine-approval",
                "pi_extension_in_local_pack:vulpine-approval",
                "id_collision:vulpine-todo-list",
                "pi_extension_in_local_pack:vulpine-todo-list",
            ],
        ),
        (
            "builtin_id_local",
            "house-voice",
            |q| q.components[0].id = "vulpine-tools".into(),
            vec!["id_collision:vulpine-tools"],
        ),
        (
            "reach_without_blake3",
            "house-voice",
            |q| q.components[0].blake3 = None,
            vec!["asset_blake3:house-voice-profile"],
        ),
        (
            "voice_without_consent",
            "house-voice",
            |q| q.components[0].consent = None,
            vec!["voice_consent:house-voice-profile"],
        ),
        (
            "unknown_top_field",
            "byo-stt-mynah",
            |q| {
                q.extra
                    .insert("postinstall".into(), serde_json::json!("./setup.sh"));
            },
            vec!["unknown_field:postinstall"],
        ),
        (
            "undeclared_contract",
            "byo-stt-mynah",
            |q| {
                q.contracts.remove("hardpoint.stt");
            },
            vec!["contract_not_declared:mynah-nemotron"],
        ),
    ]
}

#[test]
fn examples_ten_mutations_refuse_with_the_prototype_reasons() {
    let base = examples();
    let cases = mutations();
    assert_eq!(cases.len(), 10);
    for (name, from, mutate, want) in cases {
        let mut q = base[from].clone();
        mutate(&mut q);
        let got = validate(&q, &facts(), &StandIns, Mode::Source).refusal_lines();
        assert_eq!(got, want, "{name}");
    }
}

#[test]
fn examples_unknown_fields_are_refused_from_the_text_too() {
    let text = format!("{BYO_STT}\npostinstall = \"./setup.sh\"\n").replacen(
        "[contracts]",
        "postinstall = \"./setup.sh\"\n[contracts]",
        1,
    );
    // The second copy (after the last table) lands inside [[component]]: both are named.
    let pack = parse(&text);
    let got = validate(&pack, &facts(), &StandIns, Mode::Source).refusal_lines();
    assert_eq!(
        got,
        vec![
            "unknown_field:postinstall",
            "unknown_field:nemotron-3.5-asr-streaming-int8.postinstall"
        ]
    );
}

#[test]
fn more_of_section_four_is_refused() {
    let base = examples();
    let cases: Vec<(&str, Mutate, &str)> = vec![
        (
            "byo-stt-mynah",
            |q| q.components[2].sources[0] = "https://example.org/m".into(),
            "fetch_host_undeclared:nemotron-3.5-asr-streaming-int8:example.org",
        ),
        ("herdr-ops", |q| q.id = "core".into(), "id_collision:pack"),
        (
            "herdr-ops",
            |q| {
                q.targets.retain(|t| t != "pane_hosts");
                q.components.truncate(1);
            },
            "target_undeclared:vulpine-report",
        ),
        (
            "herdr-ops",
            |q| q.permissions.model_load = "auto".into(),
            "model_load",
        ),
        ("herdr-ops", |q| q.title = "x".repeat(49), "title"),
        (
            "byo-stt-mynah",
            |q| q.components[1].sha256 = Some("sha256:abc".into()),
            "hash_form:vulpine-mynah-stt.sha256",
        ),
        (
            "house-voice",
            |q| q.depends[0].range = "^1".into(),
            "range_invalid:depends.qwentts-cpp",
        ),
        (
            "byo-stt-mynah",
            |q| q.requires.push("sudo".into()),
            "requires:sudo",
        ),
    ];
    for (from, mutate, want) in cases {
        let mut q = base[from].clone();
        mutate(&mut q);
        let got = validate(&q, &facts(), &StandIns, Mode::Source).refusal_lines();
        assert_eq!(got, vec![want.to_string()], "{want}");
    }
}

#[test]
fn an_inline_mach_o_is_refused() {
    struct MachO;
    impl InlineFiles for MachO {
        fn read(&self, _: &Component, _: &str) -> Lookup {
            Lookup::Bytes(vec![0xcf, 0xfa, 0xed, 0xfe, 0, 0])
        }
    }
    let mut q = examples()["herdr-ops"].clone();
    for c in &mut q.components {
        for h in c.files.as_mut().unwrap().values_mut() {
            *h = "pending:ci".into();
        }
    }
    let got = validate(&q, &facts(), &MachO, Mode::Source).refusal_lines();
    assert_eq!(got.len(), 4);
    assert!(got.iter().all(|r| r.starts_with("inline_macho:")));
}

#[test]
#[ignore = "reads the source tree's tool catalog, which this repository does not carry"]
fn the_repo_catalog_reads_as_bundled_ids() {
    let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let ids = bundled_ids_from_repo(&repo).expect("the checkout's catalog");
    assert!(!ids.is_empty());
}
