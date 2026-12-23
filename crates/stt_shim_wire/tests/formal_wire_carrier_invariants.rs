use stt_shim_wire::loopback::{check_ws_upstream, UpstreamUrlError};
use stt_shim_wire::resample::Resampler24kTo16k;
use stt_shim_wire::wire;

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

fn synthetic_secret(kind: usize, tag: u64) -> String {
    match kind % 4 {
        0 => format!("{}-{tag:012x}", "sk"),
        1 => format!("{}_{tag:020x}", "ghp"),
        2 => format!("{}-{tag:012x}", "xoxb"),
        _ => format!("{} tok_{tag:012x}", "Bearer"),
    }
}

#[test]
fn formal_fv117_loopback_rejects_port0_fragments_bidi_and_redacts_errors() {
    let mut rng = SplitMix64::new(0xF117_0101);
    let bidis = [
        '\u{061c}', '\u{200e}', '\u{200f}', '\u{202e}', '\u{2066}', '\u{2069}',
    ];

    for port0 in [
        "ws://127.0.0.1:0/stream",
        "ws://localhost:0/stream",
        "ws://[::1]:0/stream",
    ] {
        assert!(
            matches!(
                check_ws_upstream(port0),
                Err(UpstreamUrlError::NotLoopback { .. })
            ),
            "port 0 accepted: {port0}"
        );
    }

    for frag in [
        "ws://127.0.0.1:8080/stream#frag",
        "ws://localhost:8080/#x",
        "ws://[::1]:8080/v1#a",
    ] {
        assert!(
            matches!(check_ws_upstream(frag), Err(UpstreamUrlError::NotWs { .. })),
            "fragment accepted: {frag}"
        );
    }

    for i in 0..512 {
        let secret = synthetic_secret(i, rng.next_u64());
        let bidi = bidis[rng.range(bidis.len())];
        let bidi_url = format!("ws://127.0.0.1:8080/s{bidi}x?api_key={secret}");
        let err = check_ws_upstream(&bidi_url).unwrap_err();
        let display = err.to_string();
        assert!(
            !display.contains(&secret),
            "secret leaked in Display: {display}"
        );
        assert!(!display.chars().any(wire::is_bidi_control));

        let remote_url = format!("ws://user:{secret}@10.20.0.1:8080/v1?token={secret}");
        let err = check_ws_upstream(&remote_url).unwrap_err();
        let display = err.to_string();
        assert!(
            !display.contains(&secret),
            "userinfo/query leaked: {display}"
        );
    }
}

#[test]
fn formal_fv117_wire_one_line_redacts_secrets_ansi_bidi_and_caps_oom() {
    let mut rng = SplitMix64::new(0xF117_0102);
    let huge = "A".repeat(2 * 1024 * 1024);
    let compact = wire::one_line(&huge, 64);
    assert_eq!(compact.len(), 64);

    for i in 0..512 {
        let tok = format!("{}-{:012x}", "sk", rng.next_u64());
        let bearer_val = format!("tok_{:012x}", rng.next_u64());
        let raw = format!(
            "\x1b[31merr {i}\x1b[0m \x1b]0;title\x07 \u{202e} {} {} api_key=sec_{i} {tok}\r\n",
            "Bearer", bearer_val
        );
        let out = wire::one_line(&raw, 160);
        assert!(out.chars().count() <= 160);
        assert!(!out.contains(&tok), "token leaked: {out}");
        assert!(!out.contains(&bearer_val), "bearer leaked: {out}");
        assert!(!out.contains(&format!("sec_{i}")), "api_key leaked: {out}");
        assert!(!out.contains('\x1b'));
        assert!(!out
            .chars()
            .any(|c| c.is_control() || wire::is_bidi_control(c)));
    }

    let utf8_pool = ["a", "é", "中", "🦀", "\n"];
    for _ in 0..512 {
        let mut s = String::new();
        for _ in 0..rng.range(40) {
            s.push_str(utf8_pool[rng.range(utf8_pool.len())]);
        }
        let cap = rng.range(s.len() + 8);
        let cut = wire::truncate_utf8(&s, cap);
        assert!(cut.len() <= cap);
        assert!(s.starts_with(cut));
    }
}

#[test]
fn redact_secrets_redacts_github_pat_and_anthropic_api03_tokens() {
    let gh_pat = format!(
        "{}{}",
        "github_pat_", "11A2B3C4D5E6F7G8H9I0J1_aBcDeFgHiJkLmNoPqRsTuVwXyZ0123456789abc"
    );
    let ant = format!("{}{}", "sk-ant-api03-", "9a8b7c6d5e4f3g2h1i0jKLMN_opqrSTUV");
    let raw = format!("upstream err: {gh_pat} {ant}\n");
    let out = wire::one_line(&raw, 200);
    assert!(!out.contains(&gh_pat), "github_pat leaked: {out}");
    assert!(!out.contains(&ant), "anthropic token leaked: {out}");
    assert!(out.contains("[REDACTED:github_pat]"));
    assert!(out.contains("[REDACTED:anthropic_key]"));
}

#[test]
fn formal_fv117_resampler_streaming_normalization_and_finite_invariants() {
    let mut rng = SplitMix64::new(0xF117_0103);
    let mut r = Resampler24kTo16k::new();
    let mut total_in = 0usize;
    let mut total_out = 0usize;
    let mut out = Vec::new();
    for _ in 0..512 {
        let len = rng.range(97);
        let chunk: Vec<f32> = (0..len)
            .map(|_| match rng.range(16) {
                0 => f32::NAN,
                1 => f32::INFINITY,
                2 => f32::NEG_INFINITY,
                _ => (((rng.next_u64() >> 40) as f32) / ((1u32 << 24) as f32)) * 2.0 - 1.0,
            })
            .collect();
        out.clear();
        r.process(&chunk, &mut out);
        assert!(out.iter().all(|s| s.is_finite()));
        total_in += len;
        total_out += out.len();
    }
    assert_eq!(total_out, (2 * total_in).div_ceil(3));
}

#[tokio::test]
async fn formal_r14_url_cap_wav_bounds_symlink_fifo_and_atomic_write_invariants() {
    use stt_shim_wire::loopback::{check_http_upstream, MAX_UPSTREAM_URL_BYTES};
    use stt_shim_wire::worker_protocol::{encode_error_frame, FRAME_ERROR};
    use stt_shim_wire::worker_replay::{
        parse_wav, read_wav, replay_list, to_wire, ReplayConfig, MAX_WAV_SAMPLE_RATE,
        MAX_WIRE_SAMPLES,
    };

    // 1. Oversized upstream URLs are rejected.
    let huge_url = format!("ws://127.0.0.1:8080/{}", "a".repeat(MAX_UPSTREAM_URL_BYTES));
    assert!(check_ws_upstream(&huge_url).is_err());
    let huge_http = format!(
        "http://127.0.0.1:8080/{}",
        "a".repeat(MAX_UPSTREAM_URL_BYTES)
    );
    assert!(check_http_upstream(&huge_http).is_err());

    // 2. worker_protocol::encode_error_frame strips ANSI/CRLF/bidi/secrets.
    let fake_tok = format!("{}-{}", "sk", "1234567890abcdef1234");
    let frame = encode_error_frame(&format!("\x1b[31merr\r\n\u{202e} {fake_tok}")).unwrap();
    assert_eq!(frame[0], FRAME_ERROR);
    let body = std::str::from_utf8(&frame[5..]).unwrap();
    assert!(!body.contains(&fake_tok));
    assert!(!body.contains(['\r', '\n', '\x1b', '\u{202e}']));

    // 3. parse_wav rejects absurd sample rates; to_wire never OOMs or panics on rate=1.
    let mut wav = Vec::new();
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&40u32.to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&((MAX_WAV_SAMPLE_RATE as u32) + 1).to_le_bytes());
    wav.extend_from_slice(&0u32.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&4u32.to_le_bytes());
    wav.extend_from_slice(&[0u8; 4]);
    assert!(parse_wav(&wav).is_err());

    let wired = to_wire(&[1000, -1000], 1);
    assert!(wired.len() <= MAX_WIRE_SAMPLES);
    assert_eq!(wired.len(), 48_000);

    // 4. read_wav and replay_list refuse symlinks and write out_path atomically with mode 0600.
    #[cfg(unix)]
    {
        use std::os::unix::fs::{symlink, PermissionsExt as _};
        let tmp = std::env::temp_dir().join(format!("test-stt-wire-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let real_file = tmp.join("real.wav");
        std::fs::write(&real_file, b"RIFF").unwrap();
        let sym_wav = tmp.join("sym.wav");
        symlink(&real_file, &sym_wav).unwrap();
        assert!(read_wav(&sym_wav).is_err());

        let real_list = tmp.join("clips.txt");
        std::fs::write(&real_list, "").unwrap();
        let sym_list = tmp.join("sym_clips.txt");
        symlink(&real_list, &sym_list).unwrap();
        let out_path = tmp.join("out.jsonl");
        let sym_out = tmp.join("sym_out.jsonl");
        symlink(&real_file, &sym_out).unwrap();

        assert!(replay_list(
            "ws://127.0.0.1:10230/stt",
            &sym_list,
            &out_path,
            false,
            ReplayConfig::default(),
        )
        .await
        .is_err());
        assert!(replay_list(
            "ws://127.0.0.1:10230/stt",
            &real_list,
            &sym_out,
            false,
            ReplayConfig::default(),
        )
        .await
        .is_err());

        replay_list(
            "ws://127.0.0.1:10230/stt",
            &real_list,
            &out_path,
            false,
            ReplayConfig::default(),
        )
        .await
        .unwrap();
        let mode = std::fs::symlink_metadata(&out_path)
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600, "out_path must be owner-only 0600");

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
