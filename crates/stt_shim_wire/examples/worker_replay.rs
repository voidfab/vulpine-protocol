//! A corpus replay through any STT shim on the gateway's worker wire.
//!
//! ```text
//! cargo run --release -p vulpine-stt-shim-wire --example worker_replay -- \
//!     --url ws://127.0.0.1:10230/stt --list clips.txt --out replay.jsonl
//! ```

use std::{path::PathBuf, time::Duration};

use anyhow::Result;
use clap::Parser;
use stt_shim_wire::worker_replay::{replay_list, ReplayConfig};

#[derive(Debug, Parser)]
struct Args {
    /// The shim's worker-wire url.
    #[arg(long)]
    url: String,
    /// A file of WAV paths, one per line.
    #[arg(long)]
    list: PathBuf,
    /// Where the JSON lines go.
    #[arg(long)]
    out: PathBuf,
    /// Silence after each clip (ms).
    #[arg(long, default_value_t = 1_500)]
    tail_ms: u64,
    /// The longest wait for the finals after the tail (ms).
    #[arg(long, default_value_t = 8_000)]
    wait_ms: u64,
    /// Replay the first clip once first and leave it out (a cold model's first decode).
    #[arg(long)]
    warm_up: bool,
    /// Silence before each clip (ms), sent in the same 80 ms frames.
    #[arg(long, default_value_t = 0)]
    lead_ms: u64,
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();
    let config = ReplayConfig {
        lead: Duration::from_millis(args.lead_ms),
        tail: Duration::from_millis(args.tail_ms),
        wait: Duration::from_millis(args.wait_ms),
        ..ReplayConfig::default()
    };
    replay_list(&args.url, &args.list, &args.out, args.warm_up, config).await
}
