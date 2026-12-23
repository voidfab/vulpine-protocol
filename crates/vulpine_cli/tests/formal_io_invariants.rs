use std::fs;
use std::io::Write;
#[cfg(unix)]
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

use flate2::write::GzEncoder;
use flate2::Compression;
use vulpine_cli::{messages_verbs, models_fetch, models_reach, safe_io, tool_policy, ustar};
use vulpine_protocol::{AdminPeerBook, AdminRequest, AdminResponse, ADMIN_PROTOCOL_VERSION};

struct SplitMix64(u64);

impl SplitMix64 {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next_u64() as usize) % n.max(1)
    }

    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }

    fn secret(&mut self) -> String {
        const ALPHA: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
        let len = 14 + self.below(18);
        (0..len).map(|_| char::from(*self.pick(ALPHA))).collect()
    }
}

fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("test-cli-{name}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[cfg(unix)]
fn mkfifo(path: &Path) {
    let status = std::process::Command::new("/usr/bin/mkfifo")
        .arg(path)
        .status()
        .expect("mkfifo runs");
    assert!(status.success(), "mkfifo failed for {}", path.display());
}

#[test]
fn cli_redact_secrets_and_sanitize_terminal_across_256_trials() {
    let mut rng = SplitMix64(0xF111_C101);
    let schemes = ["Bearer", "bearer", "Basic", "Token", "Digest"];
    let ansi = [
        "\x1b[31m",
        "\x1b[2J",
        "\x1b]0;pwned\x07",
        "\x1b]52;c;AAAA\x1b\\",
        "\u{202E}",
        "\u{2066}",
        "\u{200F}",
        "\x00",
    ];
    for _ in 0..256 {
        let tok = rng.secret();
        let scheme = *rng.pick(&schemes);
        let esc = *rng.pick(&ansi);
        let inputs = [
            format!("Authorization: {scheme} {tok} {esc}ok"),
            format!("https://op:{tok}@127.0.0.1:8780/ws {esc}"),
            format!("token={tok} audio_b64={tok} sk-{tok}"),
            format!("x-api-key: {tok} {esc}"),
        ];
        for raw in inputs {
            let out = safe_io::redact_secrets(&raw);
            assert!(!out.contains(&tok), "secret leaked in: {out:?}");
            assert!(!out.contains('\x1b'), "ESC leaked in: {out:?}");
            assert!(!out.contains('\u{202E}'), "bidi leaked in: {out:?}");
            assert!(!out.contains('\u{2066}'), "bidi isolate leaked in: {out:?}");
            assert!(!out.contains('\x00'), "NUL leaked in: {out:?}");
        }
    }
}

#[cfg(unix)]
#[test]
fn cli_messages_wav_follows_a_link_and_rejects_fifos_and_bad_admin_dir() {
    let dir = scratch("wav");
    let real = dir.join("real.wav");
    fs::write(&real, b"RIFF\x24\x00\x00\x00WAVEfmt ").unwrap();
    let link = dir.join("link.wav");
    symlink(&real, &link).unwrap();
    let fifo = dir.join("pipe.wav");
    mkfifo(&fifo);

    struct DummyLink;
    impl vulpine_cli::ext_pack_gateway::Link for DummyLink {
        fn call(&self, _req: AdminRequest) -> Result<AdminResponse, String> {
            Ok(AdminResponse::PeerMessages {
                book: Box::new(AdminPeerBook {
                    protocol_version: ADMIN_PROTOCOL_VERSION,
                    observed_at_ms: 1.into(),
                    outcome: "ok\x1b[31m".into(),
                    reason: Some("bad\u{202E}reason".into()),
                    message_id: Some("m1\x1b]0;title\x07".into()),
                    kept: true,
                    bindings: vec![],
                    grants: vec![],
                    seats: vec![],
                    inbox: vec![],
                }),
            })
        }
    }

    let send = |wav: &Path| {
        let argv = ["send", "office", "--wav"].map(String::from);
        let argv = [&argv[..], &[wav.display().to_string()]].concat();
        messages_verbs::run_with(&argv, false, &DummyLink)
    };
    let refused = send(&fifo);
    assert_eq!(refused.code, 2, "{}", refused.stderr);
    // A link is read as the file it points to: the same answer about the same cut header.
    assert_eq!(send(&link).code, 64);
    assert_eq!(send(&link).stderr, send(&real).stderr);

    let bad_dir_argv = vec![
        "list".to_string(),
        "--admin-dir".to_string(),
        "bad\x00dir".to_string(),
    ];
    let bad_dir = messages_verbs::run(&bad_dir_argv, false);
    assert_eq!(bad_dir.code, 64);

    let list_out = messages_verbs::run_with(&["list".to_string()], true, &DummyLink);
    assert_eq!(list_out.code, 0);
    assert!(!list_out.stdout.contains('\x1b'));
    assert!(!list_out.stdout.contains('\u{202E}'));
}

#[test]
fn cli_ustar_rejects_excessive_trailing_padding() {
    // 2 zero blocks + 1 MiB + 512 bytes of zeros (would bypass old 1 MiB take) + garbage
    let mut tar = vec![0u8; 1024 + (1 << 20) + 512];
    tar.extend_from_slice(b"HIDDEN_TRAILING_PAYLOAD");
    let mut gz = GzEncoder::new(Vec::new(), Compression::fast());
    gz.write_all(&tar).unwrap();
    let archive = gz.finish().unwrap();
    let err = ustar::walk(archive.as_slice(), |_, _| Ok(())).unwrap_err();
    assert!(
        err.0.contains("trailing padding") || err.0.contains("follow"),
        "unexpected error: {}",
        err.0
    );
}

#[test]
fn cli_models_path_and_ticket_validation_across_256_trials() {
    let mut rng = SplitMix64(0xF111_C202);
    let cache = Path::new("hf-cache");
    let bad_revs = [
        "zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz",
        "../1234567890123456789012345678901234567",
        "short",
        "0123456789abcdef0123456789abcdef0123456\n",
    ];
    let bad_segs = ["..", ".", "a\\b", "a\0b", "a\nb", ""];
    for i in 0..256 {
        let rev = bad_revs[i % bad_revs.len()];
        let seg = *rng.pick(&bad_segs);
        let url_bad_rev = format!("https://huggingface.co/org/repo/resolve/{rev}/model.gguf");
        assert!(models_fetch::hf_cache_path(cache, &url_bad_rev).is_none());
        let good_rev = "a".repeat(40);
        let url_bad_org = format!("https://huggingface.co/{seg}/repo/resolve/{good_rev}/m.gguf");
        assert!(models_fetch::hf_cache_path(cache, &url_bad_org).is_none());
        let url_bad_file = format!("https://huggingface.co/org/repo/resolve/{good_rev}/{seg}");
        assert!(models_fetch::hf_cache_path(cache, &url_bad_file).is_none());

        let bad_rel = format!("a/{seg}/b");
        assert!(!models_fetch::archive_relative_ok(&bad_rel));
        let bad_ticket = format!("abc{seg}123");
        if !seg.is_empty() {
            assert!(models_reach::read_ticket(&bad_ticket).is_err());
        }
    }
}

#[cfg(unix)]
#[test]
fn cli_tool_policy_reads_a_link_writes_none_and_rejects_fifos() {
    let dir = scratch("policy");
    let real = dir.join("real.toml");
    let text = "schema = \"vulpine.tools-policy.v1\"\nenabled = [\"fern\"]\n";
    fs::write(&real, text).unwrap();
    let link = dir.join("link.toml");
    symlink(&real, &link).unwrap();
    let fifo = dir.join("fifo.toml");
    mkfifo(&fifo);

    // People keep tools.toml in a dotfiles folder and link it into place.
    assert!(tool_policy::read_policy(&link)
        .unwrap()
        .enabled
        .contains("fern"));
    assert!(tool_policy::read_policy(&fifo).is_err());
    let fern = std::collections::BTreeSet::from(["fern"]);
    for refused in [
        tool_policy::set_enabled(&link, "demo", true).map(|_| ()),
        tool_policy::remove_enabled(&link, &fern).map(|_| ()),
    ] {
        let why = refused.unwrap_err().to_string();
        assert!(why.contains("it is a symbolic link"), "{why}");
    }
    // The link is still a link, and the file behind it is as it was.
    assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
    assert_eq!(fs::read_to_string(&real).unwrap(), text);
    assert!(tool_policy::set_enabled(&fifo, "demo", true).is_err());
}
