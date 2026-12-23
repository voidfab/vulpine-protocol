//! The progress stream of `vulpine models fetch --json`:
//! one JSON object per line on stderr, which the gateway app's setup window reads while the summary waits on stdout.
//!
//! Each line names the model (its group), the file, `bytes_done` of `bytes_total`, and a state:
//!
//! - `queued`: the file will be downloaded (sent for every such file once the disk floor passed, before any byte);
//! - `downloading`: bytes are moving (at most one line per new percent, or every 250 ms when bytes moved);
//! - `verifying`: the last byte landed and the sha256 is being compared with the pin (or a file already on disk is
//!   being hashed);
//! - `done`: the file is at its pin, under its final name;
//! - `failed`: it is not, with `error` in words (a wrong sha256, a cut that a rerun resumes, a file missing from the
//!   source folder).
//!
//! With `--source reach` one more row, `id` `reach/pack` (model `reach`), reports the pack transfer as a whole
//! while it moves (`downloading`, bytes of the pack's proven size); each file then reports `verifying` and `done` or
//! `failed` as above, once its sha256 is compared with the pin.
//!
//! The legacy keys of the first stream (`event`, `id`, `bytes`, `total`, `percent`) stay on every line for one
//! release, so a reader of the old shape keeps working.

use serde_json::{json, Value};

/// Where one file is in its fetch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FetchState {
    Queued,
    Downloading,
    Verifying,
    Done,
    Failed,
}

impl FetchState {
    pub fn word(self) -> &'static str {
        match self {
            FetchState::Queued => "queued",
            FetchState::Downloading => "downloading",
            FetchState::Verifying => "verifying",
            FetchState::Done => "done",
            FetchState::Failed => "failed",
        }
    }
}

/// One progress event: `got` of `total` bytes of `id`, in `state`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Progress {
    pub id: String,
    /// The model the file belongs to (its manifest group).
    pub group: String,
    pub file: String,
    pub got: u64,
    pub total: u64,
    pub state: FetchState,
    /// Why it failed, in words (`failed` only).
    pub error: Option<String>,
}

impl Progress {
    pub fn percent(&self) -> u64 {
        self.got.saturating_mul(100) / self.total.max(1)
    }

    /// The stream's line for this event (without the newline).
    pub fn to_json(&self) -> Value {
        let mut line = json!({
            "event": "progress",
            "model": self.group,
            "file": self.file,
            "id": self.id,
            "state": self.state.word(),
            "bytes_done": self.got,
            "bytes_total": self.total,
            "bytes": self.got,
            "total": self.total,
            "percent": self.percent(),
        });
        if let Some(error) = &self.error {
            line["error"] = json!(error);
        }
        line
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_line_carries_its_words_and_the_legacy_keys() {
        let p = Progress {
            id: "tts/a.gguf".into(),
            group: "tts".into(),
            file: "a.gguf".into(),
            got: 50,
            total: 200,
            state: FetchState::Failed,
            error: Some("the body ended at 50 of 200 bytes".into()),
        };
        let line = p.to_json();
        assert_eq!(line["state"], "failed");
        assert_eq!(line["model"], "tts");
        assert_eq!(line["bytes_done"], 50);
        assert_eq!(line["percent"], 25);
        assert_eq!(line["event"], "progress");
        assert!(line["error"].as_str().unwrap().contains("ended at 50"));
    }
}
