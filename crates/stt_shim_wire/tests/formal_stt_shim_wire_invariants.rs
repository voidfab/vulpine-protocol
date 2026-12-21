use serde_json::Value;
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

    fn unit_f32(&mut self) -> f32 {
        let u = ((self.next_u64() >> 40) as f32) / ((1u32 << 24) as f32);
        u * 2.0 - 1.0
    }
}

#[test]
fn formal_loopback_ws_upstream_ssrf_and_authority_invariants() {
    let mut rng = SplitMix64::new(0x5354_5401);
    for _ in 0..512 {
        let b1 = rng.range(256);
        let b2 = rng.range(256);
        let b3 = rng.range(256);
        let port = 1 + rng.range(65535);
        let host = match rng.range(3) {
            0 => format!("127.{b1}.{b2}.{b3}"),
            1 => "localhost".to_string(),
            _ => "[::1]".to_string(),
        };
        let valid = match rng.range(4) {
            0 => format!("ws://{host}"),
            1 => format!("ws://{host}:{port}"),
            2 => format!("ws://{host}:{port}/v1/stream?a=1"),
            _ => format!("ws://{host}/stream"),
        };
        assert_eq!(check_ws_upstream(&valid), Ok(()), "rejected valid: {valid}");

        // Random non-loopback IPv4 (first octet != 127, avoid unspecified address)
        let mut o0 = 1 + rng.range(254);
        if o0 == 127 {
            o0 = 128;
        }
        let remote = format!("ws://{o0}.{b1}.{b2}.{b3}:{port}/stream");
        assert!(
            matches!(
                check_ws_upstream(&remote),
                Err(UpstreamUrlError::NotLoopback { .. })
            ),
            "accepted remote ip: {remote}"
        );

        // Userinfo SSRF bypass variants MUST be refused
        let ssrf = format!("ws://{host}:{port}@evil.invalid/stream");
        assert!(
            matches!(
                check_ws_upstream(&ssrf),
                Err(UpstreamUrlError::NotLoopback { .. })
            ),
            "SSRF bypass accepted: {ssrf}"
        );
    }

    let adversarial_not_loopback = [
        "ws://",
        "ws:///stream",
        "ws://127.0.0.1:80@evil.invalid/stream",
        "ws://localhost:80@evil.invalid/stream",
        "ws://127.0.0.1:@evil.invalid/stream",
        "ws://[::1]@evil.invalid/stream",
        "ws://[::1]:80@evil.invalid/stream",
        "ws://[::1]evil.invalid/stream",
        "ws://[::1",
        "ws://[::1/stream",
        "ws://[::1]:bad/stream",
        "ws://[::1]:65536/stream",
        "ws://[::1]:+80/stream",
        "ws://[::1]:/stream",
        "ws://[127.0.0.1]:80/stream",
        "ws://[::ffff:127.0.0.1]:80/stream",
        "ws://::1/stream",
        "ws://127.0.0.1:65536/stream",
        "ws://127.0.0.1:notaport/stream",
        "ws://127.0.0.1:+80/stream",
        "ws://127.0.0.1:/stream",
        "ws://127.0.0.1:80\\@evil.invalid/stream",
        "ws://localhost\\@evil.invalid/stream",
        "ws://localhost.evil.invalid:80/stream",
        "ws://127.0.0.1.evil.invalid/stream",
        "ws://127.0.0.1]foo/stream",
        "ws://10.20.0.1:8090/stream",
    ];
    for url in adversarial_not_loopback {
        assert!(
            matches!(
                check_ws_upstream(url),
                Err(UpstreamUrlError::NotLoopback { .. })
            ),
            "accepted adversarial url: {url:?}"
        );
    }

    let adversarial_not_ws = [
        "wss://127.0.0.1:8090/stream",
        "http://127.0.0.1:8090/stream",
        "https://localhost:8090/stream",
        "ws://127.0.0.1:8090/stream\r\nX-Hdr: 1",
        "ws://127.0.0.1:8090/stream\n",
        "ws://127.0.0.1:8090/a b",
        "ws://127.0.0.1:8090/\x00",
        "ws://127.0.0.1:8090/\x7f",
        "",
    ];
    for url in adversarial_not_ws {
        assert!(
            matches!(check_ws_upstream(url), Err(UpstreamUrlError::NotWs { .. })),
            "accepted bad scheme/ctrl url: {url:?}"
        );
    }
}

#[test]
fn formal_resampler_chunk_invariance_and_non_finite_safety() {
    let mut rng = SplitMix64::new(0x5354_5402);
    let delay = Resampler24kTo16k::delay_seconds();
    assert!(delay.is_finite() && delay > 0.0);

    for trial in 0..256 {
        let len = rng.range(400);
        let mut input = Vec::with_capacity(len);
        for _ in 0..len {
            let s = match rng.range(32) {
                0 => f32::NAN,
                1 => f32::INFINITY,
                2 => f32::NEG_INFINITY,
                3 => f32::MAX,
                4 => f32::MIN,
                5 => -0.0_f32,
                6 => f32::MIN_POSITIVE * 0.5, // subnormal
                _ => rng.unit_f32(),
            };
            input.push(s);
        }

        let mut whole = Vec::new();
        Resampler24kTo16k::new().process(&input, &mut whole);
        let want_len = if len == 0 { 0 } else { (2 * len).div_ceil(3) };
        assert_eq!(whole.len(), want_len, "trial {trial}: length mismatch");
        for (i, &y) in whole.iter().enumerate() {
            assert!(y.is_finite(), "trial {trial} sample {i} non-finite: {y}");
        }

        // Chunked with random splits (including empty chunks) MUST match bit-for-bit.
        let mut r = Resampler24kTo16k::new();
        let mut chunked = Vec::new();
        let mut at = 0;
        while at < input.len() {
            let step = rng.range(37); // may be 0 (empty chunk)
            let end = (at + step).min(input.len());
            r.process(&input[at..end], &mut chunked);
            at = end;
        }
        r.process(&[], &mut chunked);
        assert_eq!(chunked.len(), whole.len());
        for (i, (a, b)) in chunked.iter().zip(&whole).enumerate() {
            assert_eq!(
                a.to_bits(),
                b.to_bits(),
                "trial {trial} chunk drift at {i}: {a} vs {b}"
            );
        }
    }
}

#[test]
fn formal_wire_frames_single_line_json_and_one_line_bounds() {
    let mut rng = SplitMix64::new(0x5354_5403);
    let pieces = [
        "hello",
        "\n",
        "\r\n",
        "\t",
        "\"",
        "\\",
        "\x00",
        "\x1b[31m",
        "\u{2028}",
        "🚀",
        "   ",
        "日本語",
    ];

    for _ in 0..512 {
        let mut text = String::new();
        for _ in 0..rng.range(12) {
            text.push_str(pieces[rng.range(pieces.len())]);
        }
        let uid = (rng.next_u64() & 0xffff_ffff) as u32;

        let frames = [
            wire::status(&text, uid),
            wire::ready(&text),
            wire::interim(&text, uid),
            wire::final_text(&text, uid),
            wire::flushed(),
            wire::error(&text, Some(uid)),
            wire::error(&text, None),
        ];
        for frame in &frames {
            assert!(
                !frame.contains('\n') && !frame.contains('\r'),
                "multiline frame: {frame:?}"
            );
            let v: Value = serde_json::from_str(frame).expect("valid json frame");
            assert!(v.is_object());
        }

        let v_int: Value = serde_json::from_str(&frames[2]).unwrap();
        assert_eq!(v_int["type"], "interim");
        assert_eq!(v_int["text"], text);
        assert_eq!(v_int["utteranceId"], uid);

        let v_fin: Value = serde_json::from_str(&frames[3]).unwrap();
        assert_eq!(v_fin["type"], "final");
        assert_eq!(v_fin["text"], text);
        assert_eq!(v_fin["utteranceId"], uid);

        let max_chars = rng.range(40);
        let compact = wire::one_line(&text, max_chars);
        assert!(compact.chars().count() <= max_chars);
        assert!(!compact.contains(['\n', '\r', '\t']));
        assert!(!compact.contains("  "));
    }
}
