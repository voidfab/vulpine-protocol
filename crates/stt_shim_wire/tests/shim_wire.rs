//! The shared shim parts. `cargo test -p vulpine-stt-shim-wire shim_wire`.

use std::f64::consts::PI;

use serde_json::{json, Value};
use stt_shim_wire::{
    loopback::{check_ws_upstream, UpstreamUrlError},
    resample::{Resampler24kTo16k, INPUT_RATE_HZ, OUTPUT_RATE_HZ},
    wire,
};

/// `seconds` of a sine at `hz` and amplitude `amplitude`, sampled at 24 kHz.
#[allow(clippy::cast_sign_loss, reason = "seconds is a positive test constant")]
fn sine_24k(hz: f64, amplitude: f64, seconds: f64) -> Vec<f32> {
    let n = (seconds * f64::from(INPUT_RATE_HZ)) as usize;
    (0..n)
        .map(|i| (amplitude * (2.0 * PI * hz * i as f64 / f64::from(INPUT_RATE_HZ)).sin()) as f32)
        .collect()
}

/// `input` through one resampler, `sizes` at a time (cycling), as a gateway's frames of uneven length would come.
fn chunked(input: &[f32], sizes: &[usize]) -> (Vec<f32>, Vec<usize>) {
    let mut resampler = Resampler24kTo16k::new();
    let mut out = Vec::new();
    let mut edges = Vec::new();
    let mut at = 0;
    for size in sizes.iter().cycle() {
        if at >= input.len() {
            break;
        }
        let end = (at + size).min(input.len());
        resampler.process(&input[at..end], &mut out);
        edges.push(out.len());
        at = end;
    }
    (out, edges)
}

fn whole(input: &[f32]) -> Vec<f32> {
    let mut out = Vec::new();
    Resampler24kTo16k::new().process(input, &mut out);
    out
}

fn rms(samples: &[f32]) -> f64 {
    let sum: f64 = samples.iter().map(|s| f64::from(*s).powi(2)).sum();
    (sum / samples.len() as f64).sqrt()
}

/// Every 24 kHz second makes one 16 kHz second, and a part second rounds up (an output sample needs only the input at
/// or before its own instant).
#[test]
fn shim_wire_resampler_makes_two_samples_for_every_three() {
    assert_eq!(whole(&vec![0.0; 24_000]).len(), 16_000);
    for (inputs, outputs) in [(1, 1), (2, 2), (3, 2), (4, 3), (480, 320), (481, 321)] {
        assert_eq!(whole(&vec![0.0; inputs]).len(), outputs, "{inputs} inputs");
    }
    assert_eq!((INPUT_RATE_HZ, OUTPUT_RATE_HZ), (24_000, 16_000));
}

/// The streaming property: a sine cut into uneven chunks (one sample, a few, a 20 ms frame, an 80 ms frame) comes out
/// sample for sample the same as the whole buffer in one call, so a chunk edge adds nothing to the signal.
#[test]
fn shim_wire_resampler_is_the_same_across_chunk_edges() {
    let input = sine_24k(1_000.0, 0.5, 2.0);
    let reference = whole(&input);
    assert_eq!(reference.len(), 32_000, "two seconds out");
    for sizes in [
        &[1_usize][..],
        &[7, 1, 480, 3, 1_920, 2],
        &[1_920],
        &[479, 481],
    ] {
        let (out, edges) = chunked(&input, sizes);
        assert_eq!(out.len(), reference.len(), "chunks {sizes:?}");
        let first_mismatch = out
            .iter()
            .zip(&reference)
            .position(|(a, b)| a.to_bits() != b.to_bits());
        assert_eq!(first_mismatch, None, "chunks {sizes:?}");
        // No click at an edge: the step across an edge is no larger than the sine's own largest step (2 pi f A / fs).
        let largest_step = 2.0 * PI * 1_000.0 * 0.5 / f64::from(OUTPUT_RATE_HZ);
        for &edge in edges.iter().filter(|&&edge| edge > 64 && edge < out.len()) {
            let step = f64::from((out[edge] - out[edge - 1]).abs());
            assert!(
                step <= largest_step * 1.01,
                "a {step} step at the edge before sample {edge}"
            );
        }
    }
}

/// The whole-buffer output is the sine at 16 kHz, delayed by the filter's constant delay and otherwise within 1e-3
/// (the passband at 1 kHz is flat), once the filter has filled.
#[test]
fn shim_wire_resampler_keeps_a_passband_sine() {
    let input = sine_24k(1_000.0, 0.5, 1.0);
    let out = whole(&input);
    let delay = Resampler24kTo16k::delay_seconds();
    assert!(delay > 0.0 && delay < 0.005, "delay {delay} s");
    let settled = 200;
    let worst = out
        .iter()
        .enumerate()
        .skip(settled)
        .map(|(n, y)| {
            let t = n as f64 / f64::from(OUTPUT_RATE_HZ) - delay;
            (f64::from(*y) - 0.5 * (2.0 * PI * 1_000.0 * t).sin()).abs()
        })
        .fold(0.0_f64, f64::max);
    assert!(worst < 1e-3, "worst error {worst}");
    assert!(out.len() > settled);
}

/// Above the new Nyquist (8 kHz) nothing folds back: a 10 kHz tone comes out at least 60 dB down.
#[test]
fn shim_wire_resampler_stops_what_would_alias() {
    let input = sine_24k(10_000.0, 0.5, 1.0);
    let out = whole(&input);
    let ratio = rms(&out[200..]) / rms(&input);
    assert!(ratio < 1e-3, "10 kHz kept at {ratio}");
}

/// The worker wire's frames, with the exact fields the gateway's reader takes.
#[test]
fn shim_wire_frames_are_the_worker_wire() {
    let parse = |text: String| serde_json::from_str::<Value>(&text).unwrap();
    assert_eq!(
        parse(wire::status("speech start", 3)),
        json!({"type": "status", "message": "speech start", "utteranceId": 3})
    );
    assert_eq!(
        parse(wire::ready("ready")),
        json!({"type": "status", "message": "ready"})
    );
    assert_eq!(
        parse(wire::interim("Turn on", 3)),
        json!({"type": "interim", "text": "Turn on", "utteranceId": 3})
    );
    assert_eq!(
        parse(wire::final_text("Turn on.", 3)),
        json!({"type": "final", "text": "Turn on.", "utteranceId": 3})
    );
    assert_eq!(
        parse(wire::error("bad", None)),
        json!({"type": "error", "message": "bad"})
    );
    assert_eq!(
        parse(wire::error("bad", Some(3))),
        json!({"type": "error", "message": "bad", "utteranceId": 3})
    );
    assert_eq!(wire::one_line("  a\n b\tc  ", 200), "a b c");
    assert_eq!(wire::one_line("abcdef", 3), "abc");
}

/// Only a ws:// url on this machine is an upstream, in any loopback spelling.
#[test]
fn shim_wire_takes_only_a_loopback_ws_upstream() {
    for url in [
        "ws://127.0.0.1:8090/v1/audio/stream",
        "ws://localhost:8090/v1/audio/stream?lang=en-US",
        "ws://[::1]:8090/v1/audio/stream",
        "ws://127.0.0.2",
    ] {
        assert_eq!(check_ws_upstream(url), Ok(()), "{url}");
    }
    assert!(matches!(
        check_ws_upstream("wss://127.0.0.1:8090/v1/audio/stream"),
        Err(UpstreamUrlError::NotWs { .. })
    ));
    assert!(matches!(
        check_ws_upstream("http://127.0.0.1:8090/"),
        Err(UpstreamUrlError::NotWs { .. })
    ));
    for url in [
        "ws://192.168.1.20:8090/v1/audio/stream",
        "ws://example.com/v1/audio/stream",
    ] {
        assert!(
            matches!(
                check_ws_upstream(url),
                Err(UpstreamUrlError::NotLoopback { .. })
            ),
            "{url}"
        );
    }
}
