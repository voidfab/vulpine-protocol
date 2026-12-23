//! See docs/contracts/capture.v1.md: the manifest round-trips in its closed shape, the attachment rides
//! `text_utterance` only when present, and the image header reader names PNG and JPEG sizes.

use super::*;
use crate::{ClientControl, ServerEvent};
use serde_json::json;

/// `capture.json` as the contract writes it: a still of a window with one pin, one box and one stroke.
fn manifest_json() -> serde_json::Value {
    json!({
        "version": 1,
        "id": "cap-20261023-195012-a1b2",
        "created_at_ms": 1_792_800_612_000_u64,
        "duration_ms": 0,
        "target": {
            "mode": "window",
            "app": "Zed",
            "window_title": "main.rs",
            "frame": {"x": 120.0, "y": 80.0, "width": 1280.0, "height": 800.0, "scale": 2.0}
        },
        "keyframes": [{
            "index": 1,
            "t_ms": 0,
            "file": "frames/keyframe-01.png",
            "width": 2560,
            "height": 1600,
            "ocr_text": "error[E0308]: mismatched types",
            "marked": "frames/keyframe-01-marked.png",
            "send": "send/keyframe-01.jpg"
        }],
        "marks": [
            {"kind": "pin", "t_ms": 0, "keyframe": 1, "points": [[412.0, 230.0]], "label": "1"},
            {"kind": "box", "t_ms": 0, "keyframe": 1, "points": [[10.0, 20.0], [300.0, 200.0]]},
            {"kind": "stroke", "t_ms": 0, "keyframe": 1, "points": [[5.0, 5.0], [9.0, 7.0], [14.0, 12.0]]}
        ],
        "transcript": [],
        "note": "this should compile"
    })
}

#[test]
fn the_manifest_round_trips_and_is_closed() {
    let value = manifest_json();
    let manifest: CaptureManifest = serde_json::from_value(value.clone()).unwrap();
    assert_eq!(serde_json::to_value(&manifest).unwrap(), value);
    assert_eq!(check_capture_manifest(&manifest), Ok(()));
    assert_eq!(manifest.marks[0].kind, CaptureMarkKind::Pin);
    assert_eq!(manifest.target.mode, Some(CaptureMode::Window));

    let mut extra = value.clone();
    extra["keyframes"][0]["ocr"] = json!("typo");
    assert!(serde_json::from_value::<CaptureManifest>(extra).is_err());
    let mut kind = value;
    kind["marks"][0]["kind"] = json!("arrow");
    assert!(serde_json::from_value::<CaptureManifest>(kind).is_err());
}

/// Recorder writes the same manifest with its appended optional fields and no `mode`: it parses, checks and
/// reaches the prompt block (the keyframe's own narration under it).
#[test]
fn a_recordings_manifest_is_capture_v1_too() {
    let value = json!({
        "version": 1, "id": "20261023-205601-3fa2", "created_at_ms": 1, "duration_ms": 4000,
        "target": {"app": "Brave Browser", "window_title": "Vulpine",
                   "frame": {"x": 0.0, "y": 0.0, "width": 800.0, "height": 600.0, "scale": 2.0}},
        "keyframes": [{"index": 1, "t_ms": 300, "file": "frames/frame-01.png", "width": 1600, "height": 1200,
                       "ocr_text": "Vulpine", "reason": "speech", "said": "this should be interactive"}],
        "marks": [], "transcript": [{"t_ms": 180, "text": "This should be interactive."}],
        "transcriber": {"engine": "apple_speech_analyzer", "skipped": ["gateway: not offered"]},
        "video": "recording.mov", "stopped_by": "button"
    });
    let manifest: CaptureManifest = serde_json::from_value(value.clone()).unwrap();
    assert_eq!(serde_json::to_value(&manifest).unwrap(), value);
    assert_eq!(check_capture_manifest(&manifest), Ok(()));
    let block = capture_prompt_block(&manifest, &[1], false);
    assert!(
        block.starts_with(
            "[capture: a 0:04 recording of Brave Browser \"Vulpine\"; 1 keyframe, 0 marks]"
        ),
        "{block}"
    );
    assert!(
        block.contains("said here: this should be interactive"),
        "{block}"
    );
    let mut outside = manifest.clone();
    outside.video = Some("../recording.mov".into());
    assert!(check_capture_manifest(&outside).is_err());
}

#[test]
fn the_manifest_bounds_hold() {
    let base: CaptureManifest = serde_json::from_value(manifest_json()).unwrap();
    let reason = |edit: &dyn Fn(&mut CaptureManifest)| {
        let mut manifest = base.clone();
        edit(&mut manifest);
        check_capture_manifest(&manifest).err().map(|r| r.words)
    };
    assert!(reason(&|m| m.id = "Cap_1".into()).is_some(), "id rule");
    assert!(reason(&|m| m.version = 2).is_some(), "version");
    assert!(reason(&|m| m.keyframes.clear()).is_some(), "a keyframe");
    assert!(
        reason(&|m| m.marks[0].points.push([1.0, 1.0])).is_some(),
        "a pin is one point"
    );
    assert!(
        reason(&|m| m.marks[1].points.pop().map(|_| ()).unwrap()).is_some(),
        "a box is two"
    );
    assert!(
        reason(&|m| m.marks[0].keyframe = 2).is_some(),
        "a known keyframe"
    );
    assert!(
        reason(&|m| m.marks[0].points[0] = [2561.0, 1.0]).is_some(),
        "inside it"
    );
    assert!(
        reason(&|m| m.keyframes[0].send = Some("/etc/passwd".into())).is_some(),
        "a bundle path"
    );
    assert!(
        reason(&|m| m.keyframes[0].ocr_text = "x".repeat(8_001)).is_some(),
        "OCR bound"
    );
    assert!(
        reason(&|m| m.keyframes[0].t_ms = 5).is_some(),
        "a still's keyframe is at 0"
    );
    assert_eq!(reason(&|m| m.transcript.clear()), None);
}

#[test]
fn a_capture_rides_text_utterance_only_when_present() {
    let manifest: CaptureManifest = serde_json::from_value(manifest_json()).unwrap();
    let line = ClientControl::TextUtterance {
        text: "this should compile".into(),
        stt_source: None,
        utterance_id: None,
        capture: Some(CaptureAttachment {
            manifest,
            images: vec![CaptureImage {
                keyframe: 1,
                mime_type: "image/jpeg".into(),
                width: 1568,
                height: 980,
                data: "/9j/".into(),
            }],
        }),
    };
    let value = serde_json::to_value(&line).unwrap();
    assert_eq!(value["type"], "text_utterance");
    assert_eq!(value["capture"]["images"][0]["mime_type"], "image/jpeg");
    assert_eq!(value["capture"]["manifest"]["keyframes"][0]["index"], 1);
    assert_eq!(
        serde_json::from_value::<ClientControl>(value).unwrap(),
        line
    );

    let plain = serde_json::to_value(ClientControl::TextUtterance {
        text: "hi".into(),
        stt_source: None,
        utterance_id: None,
        capture: None,
    })
    .unwrap();
    assert_eq!(plain, json!({"type": "text_utterance", "text": "hi"}));

    let echoed = ServerEvent::UserTranscript {
        session_id: "s".into(),
        text: "this should compile".into(),
        final_: true,
        confidence: Some(1.0),
        replaces: None,
        utterance_id: None,
        capture: Some(CaptureSummary {
            id: "cap-1".into(),
            keyframes: 1,
            images: 1,
            marks: 3,
            transcript_lines: 0,
            text_only: false,
        }),
    };
    let value = serde_json::to_value(&echoed).unwrap();
    assert_eq!(value["capture"]["marks"], 3);
    assert_eq!(
        serde_json::from_value::<ServerEvent>(value).unwrap(),
        echoed
    );
}

#[test]
fn the_header_reader_names_png_and_jpeg_sizes() {
    let mut png = b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR".to_vec();
    png.extend_from_slice(&1568_u32.to_be_bytes());
    png.extend_from_slice(&980_u32.to_be_bytes());
    assert_eq!(image_dimensions(&png), Some((ImageMime::Png, 1568, 980)));
    // SOI, an APP0 of 16 bytes, then SOF0 with height 980 and width 1568.
    let mut jpeg = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10];
    jpeg.extend_from_slice(&[0; 14]);
    jpeg.extend_from_slice(&[0xFF, 0xC0, 0x00, 0x11, 0x08, 0x03, 0xD4, 0x06, 0x20, 0x03]);
    assert_eq!(image_dimensions(&jpeg), Some((ImageMime::Jpeg, 1568, 980)));
    assert_eq!(image_dimensions(b"GIF89a"), None);
    assert_eq!(image_dimensions(&png[..20]), None);
}

#[test]
fn the_turn_words_fall_back_to_the_narration_then_a_default() {
    let mut manifest: CaptureManifest = serde_json::from_value(manifest_json()).unwrap();
    assert_eq!(capture_turn_words(&manifest), "this should compile");
    manifest.note = None;
    assert_eq!(capture_turn_words(&manifest), CAPTURE_DEFAULT_WORDS);
    manifest.transcript.push(CaptureTranscriptLine {
        t_ms: 0,
        text: "this button".into(),
    });
    assert_eq!(capture_turn_words(&manifest), "this button");
}
