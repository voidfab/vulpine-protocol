//! Word-timed caption cue segmentation and SRT / WebVTT / JSON emitters.

use serde::{Deserialize, Serialize};

use super::AudioViewError;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WordTiming {
    pub word: String,
    pub start_ms: u64,
    pub end_ms: u64,
}

impl WordTiming {
    pub fn new(
        word: impl Into<String>,
        start_ms: u64,
        end_ms: u64,
    ) -> Result<Self, AudioViewError> {
        let trimmed = word.into().trim().to_owned();
        if trimmed.is_empty() {
            return Err(AudioViewError::invalid("word must be a non-empty string"));
        }
        if end_ms < start_ms {
            return Err(AudioViewError::invalid(format!(
                "end_ms ({end_ms}) must be >= start_ms ({start_ms})"
            )));
        }
        Ok(Self {
            word: trimmed,
            start_ms,
            end_ms,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CueConfig {
    pub max_chars_per_line: usize,
    pub max_lines: usize,
    pub max_duration_ms: u64,
    pub min_duration_ms: u64,
    pub pause_break_ms: u64,
}

impl Default for CueConfig {
    fn default() -> Self {
        Self {
            max_chars_per_line: 42,
            max_lines: 2,
            max_duration_ms: 5000,
            min_duration_ms: 700,
            pause_break_ms: 450,
        }
    }
}

impl CueConfig {
    pub fn validate(&self) -> Result<(), AudioViewError> {
        if self.max_chars_per_line == 0 {
            return Err(AudioViewError::invalid("max_chars_per_line must be >= 1"));
        }
        if self.max_lines == 0 {
            return Err(AudioViewError::invalid("max_lines must be >= 1"));
        }
        let min_max = self.min_duration_ms.max(1);
        if self.max_duration_ms < min_max {
            return Err(AudioViewError::invalid(format!(
                "max_duration_ms ({}) must be >= {min_max}",
                self.max_duration_ms
            )));
        }
        if self.pause_break_ms == 0 {
            return Err(AudioViewError::invalid("pause_break_ms must be >= 1"));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CueSegment {
    pub index: usize,
    pub start_ms: u64,
    pub end_ms: u64,
    pub lines: Vec<String>,
    pub text: String,
    pub words: Vec<WordTiming>,
}

#[derive(Debug, Serialize)]
struct CueJsonRecord<'a> {
    index: usize,
    start_ms: u64,
    end_ms: u64,
    start_srt: String,
    end_srt: String,
    start_vtt: String,
    end_vtt: String,
    lines: &'a [String],
    text: &'a str,
    words: &'a [WordTiming],
}

#[derive(Debug, Serialize)]
struct CuesJsonPayload<'a> {
    schema: &'static str,
    cue_count: usize,
    cues: Vec<CueJsonRecord<'a>>,
}

fn wrap_cue_words(words: &[WordTiming], max_chars: usize, max_lines: usize) -> Option<Vec<String>> {
    if words.is_empty() {
        return Some(Vec::new());
    }
    if max_lines == 1 {
        let joined = words
            .iter()
            .map(|w| w.word.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        return if joined.chars().count() <= max_chars || words.len() == 1 {
            Some(vec![joined])
        } else {
            None
        };
    }
    let mut lines = Vec::new();
    let mut cur = words[0].word.clone();
    for tok in &words[1..] {
        let candidate_len = cur.chars().count() + 1 + tok.word.chars().count();
        if candidate_len <= max_chars {
            cur.push(' ');
            cur.push_str(&tok.word);
        } else {
            lines.push(cur);
            cur = tok.word.clone();
        }
    }
    lines.push(cur);
    if lines.len() > max_lines {
        return None;
    }
    if max_lines == 2 && lines.len() == 2 && words.len() >= 3 {
        let mut best_split: Option<(String, String)> = None;
        let mut best_diff = usize::MAX;
        for split in 1..words.len() {
            let l1 = words[..split]
                .iter()
                .map(|w| w.word.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            let l2 = words[split..]
                .iter()
                .map(|w| w.word.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            let c1 = l1.chars().count();
            let c2 = l2.chars().count();
            if c1 <= max_chars && c2 <= max_chars {
                let diff = c1.abs_diff(c2);
                if diff < best_diff {
                    best_diff = diff;
                    best_split = Some((l1, l2));
                }
            }
        }
        if let Some((l1, l2)) = best_split {
            return Some(vec![l1, l2]);
        }
    }
    Some(lines)
}

fn ends_with_punct(word: &str, charset: &[char]) -> bool {
    let trimmed = word.trim_end_matches(['"', '\'', '”', '’', ')', ']']);
    trimmed.chars().last().is_some_and(|c| charset.contains(&c))
}

pub fn build_timed_cues(
    words: &[WordTiming],
    config: &CueConfig,
) -> Result<Vec<CueSegment>, AudioViewError> {
    config.validate()?;
    if words.is_empty() {
        return Ok(Vec::new());
    }
    let mut normalized = Vec::with_capacity(words.len());
    let mut prev_start: Option<u64> = None;
    for w in words {
        let item = WordTiming::new(w.word.clone(), w.start_ms, w.end_ms)?;
        if let Some(prev) = prev_start {
            if item.start_ms < prev {
                return Err(AudioViewError::invalid(format!(
                    "words must be in non-decreasing start_ms order ({} < {prev})",
                    item.start_ms
                )));
            }
        }
        prev_start = Some(item.start_ms);
        normalized.push(item);
    }

    let mut groups: Vec<Vec<WordTiming>> = Vec::new();
    let mut current: Vec<WordTiming> = Vec::new();
    for w in normalized {
        if current.is_empty() {
            current.push(w);
            continue;
        }
        let last = &current[current.len() - 1];
        let gap = w.start_ms.saturating_sub(last.end_ms);
        let dur = w.end_ms.saturating_sub(current[0].start_ms);
        let cur_chars = current
            .iter()
            .map(|item| item.word.chars().count())
            .sum::<usize>()
            + current.len().saturating_sub(1);
        let mut candidate = current.clone();
        candidate.push(w.clone());
        let fits =
            wrap_cue_words(&candidate, config.max_chars_per_line, config.max_lines).is_some();
        let should_break = gap >= config.pause_break_ms
            || dur > config.max_duration_ms
            || !fits
            || ends_with_punct(&last.word, &['.', '!', '?'])
            || (ends_with_punct(&last.word, &[',', ';', ':'])
                && cur_chars >= config.max_chars_per_line);
        if should_break {
            groups.push(current);
            current = vec![w];
        } else {
            current.push(w);
        }
    }
    if !current.is_empty() {
        groups.push(current);
    }

    let mut cues = Vec::with_capacity(groups.len());
    for idx in 0..groups.len() {
        let grp = &groups[idx];
        let start_ms = grp[0].start_ms;
        let raw_end = grp[grp.len() - 1].end_ms;
        let mut end_ms = raw_end.max(start_ms.saturating_add(config.min_duration_ms));
        if idx + 1 < groups.len() {
            end_ms = end_ms.min(groups[idx + 1][0].start_ms).max(raw_end);
        }
        let lines = wrap_cue_words(grp, config.max_chars_per_line, config.max_lines)
            .unwrap_or_else(|| {
                vec![grp
                    .iter()
                    .map(|item| item.word.as_str())
                    .collect::<Vec<_>>()
                    .join(" ")]
            });
        let text = lines.join("\n");
        cues.push(CueSegment {
            index: idx + 1,
            start_ms,
            end_ms,
            lines,
            text,
            words: grp.clone(),
        });
    }
    Ok(cues)
}

fn format_cue_timestamp(ms: u64, sep: char) -> String {
    let hours = ms / 3_600_000;
    let rem = ms % 3_600_000;
    let minutes = rem / 60_000;
    let rem = rem % 60_000;
    let seconds = rem / 1_000;
    let millis = rem % 1_000;
    format!("{hours:02}:{minutes:02}:{seconds:02}{sep}{millis:03}")
}

pub fn format_srt_timestamp(ms: u64) -> String {
    format_cue_timestamp(ms, ',')
}

pub fn format_vtt_timestamp(ms: u64) -> String {
    format_cue_timestamp(ms, '.')
}

/// A cue's text as both formats can hold it: control characters (a line break too) as spaces, and no `-->`, which only a
/// timing line may carry. One character stays one character, so the wrapping still fits.
fn plain_text(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .replace("-->", "- >")
}

/// The same as WebVTT cue text, where `<` opens a tag and `&` an escape.
fn vtt_text(text: &str) -> String {
    plain_text(text)
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// The cue's lines, each through `text`.
fn body(cue: &CueSegment, text: fn(&str) -> String) -> String {
    let lines: Vec<String> = cue.lines.iter().map(|line| text(line)).collect();
    lines.join("\n")
}

pub fn emit_srt(cues: &[CueSegment]) -> String {
    if cues.is_empty() {
        return String::new();
    }
    let blocks: Vec<String> = cues
        .iter()
        .map(|cue| {
            format!(
                "{}\n{} --> {}\n{}",
                cue.index,
                format_srt_timestamp(cue.start_ms),
                format_srt_timestamp(cue.end_ms),
                body(cue, plain_text)
            )
        })
        .collect();
    format!("{}\n", blocks.join("\n\n"))
}

pub fn emit_webvtt(cues: &[CueSegment], inline_word_timestamps: bool) -> String {
    let mut blocks = Vec::with_capacity(cues.len() + 1);
    blocks.push("WEBVTT".to_owned());
    for cue in cues {
        let header = format!(
            "{} --> {}",
            format_vtt_timestamp(cue.start_ms),
            format_vtt_timestamp(cue.end_ms)
        );
        let body = if !inline_word_timestamps || cue.words.is_empty() {
            body(cue, vtt_text)
        } else {
            let mut word_idx = 0usize;
            let mut rendered_lines = Vec::with_capacity(cue.lines.len());
            for line in &cue.lines {
                let line_chars = line.chars().count();
                let mut parts = Vec::new();
                let mut acc = 0usize;
                while word_idx < cue.words.len() {
                    let wt = &cue.words[word_idx];
                    let w_chars = wt.word.chars().count();
                    let needed = if parts.is_empty() {
                        w_chars
                    } else {
                        acc + 1 + w_chars
                    };
                    if !parts.is_empty() && needed > line_chars {
                        break;
                    }
                    parts.push(format!(
                        "<{}>{}",
                        format_vtt_timestamp(wt.start_ms),
                        vtt_text(&wt.word)
                    ));
                    acc = needed;
                    word_idx += 1;
                }
                rendered_lines.push(parts.join(" "));
            }
            rendered_lines.join("\n")
        };
        blocks.push(format!("{header}\n{body}"));
    }
    format!("{}\n", blocks.join("\n\n"))
}

pub fn emit_cues_json(cues: &[CueSegment]) -> Result<String, AudioViewError> {
    let payload = CuesJsonPayload {
        schema: "vulpine.audio_views.cues/1",
        cue_count: cues.len(),
        cues: cues
            .iter()
            .map(|cue| CueJsonRecord {
                index: cue.index,
                start_ms: cue.start_ms,
                end_ms: cue.end_ms,
                start_srt: format_srt_timestamp(cue.start_ms),
                end_srt: format_srt_timestamp(cue.end_ms),
                start_vtt: format_vtt_timestamp(cue.start_ms),
                end_vtt: format_vtt_timestamp(cue.end_ms),
                lines: &cue.lines,
                text: &cue.text,
                words: &cue.words,
            })
            .collect(),
    };
    serde_json::to_string_pretty(&payload)
        .map_err(|err| AudioViewError::invalid(format!("json encode failed: {err}")))
}
