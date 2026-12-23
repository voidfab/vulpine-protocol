//! `vulpine messages` over a fake link: the request each verb sends, the exit codes, and the
//! text and JSON it prints.

use std::cell::RefCell;

use vulpine_protocol::{
    AdminPeerBinding, AdminPeerBook, AdminPeerGrant, AdminPeerMessagesOp, AdminPeerSeat,
    AdminRequest, AdminResponse, ADMIN_PROTOCOL_VERSION,
};

use super::*;

struct Fake {
    sent: RefCell<Vec<AdminRequest>>,
    outcome: &'static str,
    reason: Option<&'static str>,
}

impl Fake {
    fn answering(outcome: &'static str, reason: Option<&'static str>) -> Self {
        Self {
            sent: RefCell::default(),
            outcome,
            reason,
        }
    }
}

impl Link for Fake {
    fn call(&self, request: AdminRequest) -> Result<AdminResponse, String> {
        self.sent.borrow_mut().push(request);
        Ok(AdminResponse::PeerMessages {
            book: Box::new(AdminPeerBook {
                protocol_version: ADMIN_PROTOCOL_VERSION,
                observed_at_ms: 1.into(),
                outcome: self.outcome.into(),
                reason: self.reason.map(Into::into),
                kept: true,
                bindings: vec![AdminPeerBinding {
                    label: "kitchen".into(),
                    device: "3f2a9c1e".into(),
                    seated: true,
                    queued: 2,
                }],
                grants: vec![AdminPeerGrant {
                    a: "kitchen".into(),
                    b: "the phone".into(),
                }],
                seats: vec![AdminPeerSeat {
                    device: "3f2a9c1e".into(),
                    room: Some("kitchen".into()),
                    label: Some("kitchen".into()),
                }],
                message_id: None,
                inbox: Vec::new(),
            }),
        })
    }
}

fn argv(words: &[&str]) -> Vec<String> {
    words.iter().map(|w| (*w).to_string()).collect()
}

#[test]
fn each_verb_sends_its_op_and_prints_the_book() {
    let fake = Fake::answering("bound", None);
    let out = run_with(
        &argv(&["bind", "the phone", "--device", "3f2a9c1e"]),
        true,
        &fake,
    );
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(out.stdout.starts_with("bound\n"), "{}", out.stdout);
    assert!(
        out.stdout.contains("kitchen <-> the phone"),
        "{}",
        out.stdout
    );
    assert!(
        out.stdout.contains("3f2a9c1e  room kitchen"),
        "{}",
        out.stdout
    );
    let out = run_with(&argv(&["grant", "kitchen", "the phone"]), true, &fake);
    assert_eq!(out.code, 0);
    let out = run_with(&argv(&["list", "--json"]), true, &fake);
    let value: serde_json::Value = serde_json::from_str(&out.stdout).unwrap();
    assert_eq!(value["schema"], "vulpine.messages.v1");
    assert_eq!(value["book"]["bindings"][0]["queued"], 2);
    let sent = fake.sent.borrow();
    assert_eq!(
        sent.iter()
            .map(|request| match request {
                AdminRequest::PeerMessages { op } => op.clone(),
                other => panic!("not a book request: {other:?}"),
            })
            .collect::<Vec<_>>(),
        vec![
            AdminPeerMessagesOp::Bind {
                label: "the phone".into(),
                device: Some("3f2a9c1e".into()),
            },
            AdminPeerMessagesOp::Grant {
                a: "kitchen".into(),
                b: "the phone".into(),
            },
            AdminPeerMessagesOp::List,
        ]
    );
}

#[test]
fn a_refusal_exits_one_and_bad_words_never_reach_the_gateway() {
    let fake = Fake::answering("refused", Some("ambiguous"));
    let out = run_with(&argv(&["bind", "kitchen"]), true, &fake);
    assert_eq!(out.code, 1);
    assert!(
        out.stdout.starts_with("refused (ambiguous)\n"),
        "{}",
        out.stdout
    );
    for words in [
        vec!["grant", "kitchen"],
        vec!["bind", "10.20.0.2"],
        vec!["unbind", "kitchen", "--device", "3f2a9c1e"],
        vec!["shout", "kitchen"],
        vec![],
    ] {
        let out = run_with(&argv(&words), true, &fake);
        assert_eq!(out.code, 64, "{words:?}: {}", out.stderr);
    }
    assert_eq!(
        fake.sent.borrow().len(),
        1,
        "only the well-formed bind was sent"
    );
}

fn make_wav(
    format_tag: u16,
    channels: u16,
    sample_rate: u32,
    bits: u16,
    extra_chunks: &[(&[u8; 4], &[u8])],
    pcm: &[u8],
) -> Vec<u8> {
    let mut chunks = Vec::new();
    let block_align = channels * (bits / 8);
    let byte_rate = sample_rate * u32::from(block_align);
    chunks.extend_from_slice(b"fmt ");
    chunks.extend_from_slice(&16u32.to_le_bytes());
    chunks.extend_from_slice(&format_tag.to_le_bytes());
    chunks.extend_from_slice(&channels.to_le_bytes());
    chunks.extend_from_slice(&sample_rate.to_le_bytes());
    chunks.extend_from_slice(&byte_rate.to_le_bytes());
    chunks.extend_from_slice(&block_align.to_le_bytes());
    chunks.extend_from_slice(&bits.to_le_bytes());
    for (id, payload) in extra_chunks {
        chunks.extend_from_slice(*id);
        chunks.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        chunks.extend_from_slice(payload);
        if payload.len() % 2 == 1 {
            chunks.push(0);
        }
    }
    chunks.extend_from_slice(b"data");
    chunks.extend_from_slice(&(pcm.len() as u32).to_le_bytes());
    chunks.extend_from_slice(pcm);
    if pcm.len() % 2 == 1 {
        chunks.push(0);
    }
    let mut out = Vec::with_capacity(12 + chunks.len());
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&((4 + chunks.len()) as u32).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(&chunks);
    out
}

#[test]
fn send_handles_text_and_valid_mono_16bit_wavs_at_16_24_48_khz() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::answering("sent", None);

    let out = run_with(&argv(&["send", "the phone", "Dinner's ready"]), true, &fake);
    assert_eq!(out.code, 0, "{}", out.stderr);

    for rate in [16_000u32, 24_000, 48_000] {
        // 250 ms of non-zero PCM with an odd-sized extra chunk before `data`.
        let samples = (rate / 4) as usize;
        let pcm: Vec<u8> = (0..samples)
            .flat_map(|i| ((i as i16).wrapping_mul(17)).to_le_bytes())
            .collect();
        let wav = make_wav(1, 1, rate, 16, &[(b"JUNK", b"abc")], &pcm);
        let path = dir.path().join(format!("clip-{rate}.wav"));
        std::fs::write(&path, &wav).unwrap();
        let path_str = path.to_string_lossy().to_string();
        let out = run_with(
            &argv(&["send", "the phone", "--wav", &path_str]),
            true,
            &fake,
        );
        assert_eq!(out.code, 0, "rate {rate}: {}", out.stderr);
        let expected_b64 = encode_base64(&pcm);
        assert!(!out.stdout.contains(&expected_b64[..16]));
        assert!(!out.stderr.contains(&expected_b64[..16]));
        let sent = fake.sent.borrow();
        let AdminRequest::PeerMessages {
            op:
                AdminPeerMessagesOp::Send {
                    to,
                    text: None,
                    voice: Some(voice),
                },
        } = sent.last().unwrap()
        else {
            panic!("expected voice send op");
        };
        assert_eq!(to, "the phone");
        assert_eq!(voice.sample_rate_hz, rate);
        assert_eq!(voice.duration_ms, 250);
        assert_eq!(voice.audio_b64, expected_b64);
        assert!(voice.to_body().valid());
    }
}

#[test]
fn send_rejects_ambiguous_args_and_bad_wavs() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::answering("sent", None);
    let good_pcm = vec![0u8; 3200];
    let good_path = dir.path().join("good.wav");
    std::fs::write(&good_path, make_wav(1, 1, 16_000, 16, &[], &good_pcm)).unwrap();
    let good_str = good_path.to_string_lossy().to_string();

    for words in [
        vec!["send", "the phone"],
        vec!["send", "the phone", "hello", "--wav", &good_str],
        vec!["list", "--wav", &good_str],
    ] {
        let out = run_with(&argv(&words), true, &fake);
        assert_eq!(out.code, 64, "{words:?}: {}", out.stderr);
    }

    let missing_out = run_with(
        &argv(&["send", "the phone", "--wav", "/nonexistent/clip.wav"]),
        true,
        &fake,
    );
    assert_eq!(missing_out.code, 2, "{}", missing_out.stderr);

    let mut truncated = make_wav(1, 1, 16_000, 16, &[], &good_pcm);
    truncated.truncate(truncated.len() - 10);
    for (name, bytes) in [
        ("stereo", make_wav(1, 2, 16_000, 16, &[], &good_pcm)),
        ("8bit", make_wav(1, 1, 16_000, 8, &[], &good_pcm)),
        ("float", make_wav(3, 1, 16_000, 16, &[], &good_pcm)),
        ("bad-rate", make_wav(1, 1, 22_050, 16, &[], &good_pcm)),
        ("empty", make_wav(1, 1, 16_000, 16, &[], &[])),
        ("truncated", truncated),
        ("not-riff", b"OggS\x00\x00\x00\x00\x00\x00\x00\x00".to_vec()),
        (
            "oversized",
            make_wav(1, 1, 48_000, 16, &[], &vec![0u8; PEER_VOICE_MAX_BYTES + 2]),
        ),
    ] {
        assert!(
            parse_voice_wav(&bytes).is_err(),
            "expected {name} wav to be rejected"
        );
    }
    assert!(fake.sent.borrow().is_empty());
}
