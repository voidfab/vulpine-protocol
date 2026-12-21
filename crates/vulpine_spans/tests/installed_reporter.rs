//! The INSTALLED reporter (the gateway's real one, writing `spans-<date>.jsonl`), not the test capture: a
//! root that follows from an ended `stt.final`, with its stage and leg children, reaches the day's file. One process
//! per integration test file, so this is the only reporter here.

use std::fs;

use fastrace::collector::SpanContext;
use fastrace::Span;
use vulpine_spans::{install, root_context, Settings};

#[test]
fn spans_a_turn_following_an_ended_final_reaches_the_installed_reporters_file() {
    let dir = tempfile::tempdir().unwrap();
    install(Settings {
        enabled: true,
        sample_one_in: 1,
        max_mib_per_day: 32,
        dir: dir.path().to_path_buf(),
    })
    .unwrap();

    let final_span = Span::root("stt.final", root_context());
    let context = SpanContext::from_span(&final_span).expect("a sampled final");
    drop(final_span);

    // A turn lasts seconds, across the background thread's reporting ticks, and its spans end on another thread
    // than the one that began them (the gateway's session task moves between runtime workers).
    let turn = Span::root("turn", context);
    let stage = Span::enter_with_parent("turn.brain_first_token", &turn);
    let leg = Span::enter_with_parent("brain.queue", &stage);
    std::thread::sleep(std::time::Duration::from_millis(1_200));
    std::thread::spawn(move || {
        drop(leg);
        drop(stage);
        std::thread::sleep(std::time::Duration::from_millis(700));
        drop(turn);
    })
    .join()
    .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(1_200));

    let mut text = String::new();
    for entry in fs::read_dir(dir.path()).unwrap() {
        text.push_str(&fs::read_to_string(entry.unwrap().path()).unwrap());
    }
    for name in ["stt.final", "turn", "turn.brain_first_token", "brain.queue"] {
        assert!(
            text.contains(&format!("\"name\":\"{name}\"")),
            "no `{name}` row in the span file: {text}"
        );
    }
}
