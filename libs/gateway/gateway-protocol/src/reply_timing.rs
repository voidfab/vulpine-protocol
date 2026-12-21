//! A single accepted playback receipt projected to portable card.v1 tables.
//! This is a presentation convention, never an authorization to take action.
use crate::{AdminTurnStages, CardSpec, PanelBlock, TableSpec, TextBlock, ADMIN_TURN_STAGES};

/// Relative timings only. Never carry a turn id or a wall-clock timestamp to the card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReplyTiming {
    spans: [(u32, u32); ADMIN_TURN_STAGES.len()],
}

impl ReplyTiming {
    pub const PREVIOUS: usize = 10;
    pub const LABELS: [&'static str; ADMIN_TURN_STAGES.len()] = [
        "Commit",
        "First text",
        "Voice request",
        "First audio",
        "Playback",
    ];

    pub fn from_tracks(record: &AdminTurnStages) -> Option<Self> {
        if record.stages.len() != ADMIN_TURN_STAGES.len()
            || record
                .stages
                .iter()
                .zip(ADMIN_TURN_STAGES)
                .any(|(s, name)| s.stage != name)
        {
            return None;
        }
        Self::from_spans(std::array::from_fn(|i| {
            let s = &record.stages[i];
            (s.start_ms, s.end_ms)
        }))
    }

    /// Validate ordered commit, first text, request, audio and playback
    /// bounds without allocating Admin's stage names on the receipt path.
    pub fn from_spans(spans: [(u32, u32); ADMIN_TURN_STAGES.len()]) -> Option<Self> {
        // A speculative first token may predate commit. Its *wait* is zero;
        // moving the remaining stages forward would misstate time to playback.
        let valid = spans[0].0 == 0
            && spans.iter().all(|(a, b)| a <= b && *b != u32::MAX)
            && spans[1].0 == spans[0].1.min(spans[1].1)
            && spans[1..].windows(2).all(|pair| pair[0].1 == pair[1].0)
            && spans[4].1 >= spans[0].1;
        valid.then_some(Self { spans })
    }

    pub fn total_ms(&self) -> u32 {
        self.spans[4].1
    }

    pub fn spans(&self) -> &[(u32, u32)] {
        &self.spans
    }

    /// Only attribute the largest measured wait when there is a unique one.
    pub fn dominant(&self) -> Option<usize> {
        let lengths = self.spans.map(|(a, b)| b - a);
        let longest = lengths.iter().max()?;
        let mut winners = lengths.iter().enumerate().filter(|(_, n)| *n == longest);
        let (i, _) = winners.next()?;
        winners.next().is_none().then_some(i)
    }

    /// The pinned reading's exact spoken sentence and the byte boundary just
    /// after the longest wait's unit. Do not highlight a tie or guess the
    /// measurement from a number elsewhere in a transcript.
    pub fn narration(&self) -> (String, Option<usize>) {
        let total = self.total_ms();
        let Some(i) = self.dominant() else {
            return (
                format!("The reply took {total} ms. No single stage stood out."),
                None,
            );
        };
        let (start, end) = self.spans[i];
        let detail = format!("{} took the longest: {} ms", Self::LABELS[i], end - start);
        (format!("{detail} out of {total} ms."), Some(detail.len()))
    }

    /// Earlier replies are supplied newest first, excluding this reply.
    pub fn card(&self, earlier: Option<&[Self]>) -> CardSpec {
        self.project(earlier.map(|history| self.comparison(history)))
    }

    /// A follow-up needs just the new words and rows, not another waterfall.
    pub fn comparison(&self, earlier: &[Self]) -> (String, Option<TableSpec>) {
        let totals = earlier
            .iter()
            .take(Self::PREVIOUS)
            .map(Self::total_ms)
            .collect::<Vec<_>>();
        self.compare_totals(&totals)
    }

    fn compare_totals(&self, prior: &[u32]) -> (String, Option<TableSpec>) {
        let total = self.total_ms();
        let summary = match prior {
            [] => {
                return (
                    format!("No earlier replies were measured. This one took {total} ms."),
                    None,
                )
            }
            [only] => {
                let relation = match only.cmp(&total) {
                    std::cmp::Ordering::Less => "was faster",
                    std::cmp::Ordering::Equal => "took just as long",
                    std::cmp::Ordering::Greater => "was slower",
                };
                format!("The one earlier reply {relation}.")
            }
            _ => {
                let faster = prior.iter().filter(|&&ms| ms < total).count();
                let verb = if faster == 1 { "was" } else { "were" };
                format!("{faster} of {} earlier replies {verb} faster.", prior.len())
            }
        };
        let table = TableSpec {
            columns: vec!["Reply".into(), "Total".into()],
            rows: prior
                .iter()
                .enumerate()
                .map(|(i, ms)| vec![format!("{} earlier", i + 1), format!("{ms} ms")])
                .collect(),
        };
        (summary, Some(table))
    }

    fn project(&self, comparison: Option<(String, Option<TableSpec>)>) -> CardSpec {
        let total = self.total_ms();
        let mut rows = Self::LABELS
            .iter()
            .zip(self.spans)
            .map(|(label, (start, end))| {
                vec![
                    (*label).into(),
                    format!("{} ms", end - start),
                    format!("{start} ms → {end} ms"),
                ]
            })
            .collect::<Vec<_>>();
        rows.push(vec![
            "This reply".into(),
            format!("{total} ms"),
            format!("0 ms → {total} ms"),
        ]);
        let mut blocks = vec![PanelBlock::Table(TableSpec {
            columns: vec![
                "Stage".into(),
                "Wait".into(),
                "From final transcript".into(),
            ],
            rows,
        })];
        let summary = match comparison {
            None => self.narration().0,
            Some((finding, table)) => {
                blocks.extend(table.map(PanelBlock::Table));
                finding
            }
        };
        CardSpec {
            title: "Reply timing".into(),
            subtitle: None,
            summary,
            headline: None,
            flag: None,
            blocks,
            note: None,
        }
    }

    /// The rich renderer is strictly additive. Any difference, even in the
    /// supplied finding, leaves the original data in the ordinary table view.
    pub fn recognize(card: &CardSpec) -> Option<(Self, Option<Vec<u32>>)> {
        let [PanelBlock::Table(first), tail @ ..] = card.blocks.as_slice() else {
            return None;
        };
        if card.title != "Reply timing" || first.rows.len() != Self::LABELS.len() + 1 {
            return None;
        }
        let ms = |s: &str| {
            s.strip_suffix(" ms")?
                .parse::<u32>()
                .ok()
                .filter(|n| *n != u32::MAX)
        };
        let mut spans = [(0, 0); ADMIN_TURN_STAGES.len()];
        for (span, row) in spans.iter_mut().zip(&first.rows) {
            let (start, end) = row.get(2)?.split_once(" → ")?;
            *span = (ms(start)?, ms(end)?);
        }
        let timing = Self::from_spans(spans)?;
        let earlier = match tail {
            [] if card.summary.starts_with("No earlier") => Some(Vec::new()),
            [] => None,
            [PanelBlock::Table(t)] if (1..=Self::PREVIOUS).contains(&t.rows.len()) => Some(
                t.rows
                    .iter()
                    .map(|r| ms(r.get(1)?))
                    .collect::<Option<Vec<_>>>()?,
            ),
            _ => return None,
        };
        let comparison = earlier.as_deref().map(|prior| timing.compare_totals(prior));
        (timing.project(comparison) == *card).then_some((timing, earlier))
    }

    /// Preserve the complete comparison on a text-only card. The six waits
    /// (including the total) and ten prior totals each fit on one block,
    /// even at ten digits per value. Never paraphrase a lookalike table.
    pub(crate) fn compact(card: &mut CardSpec) -> Option<usize> {
        let (timing, earlier) = Self::recognize(card)?;
        let PanelBlock::Table(first) = &card.blocks[0] else {
            return None;
        };
        // Normally every wait starts where the previous one ended. With
        // prefetch the first token can arrive *before* commit. Preserve
        // that one offset or the waits appear to contradict the total.
        let first_text = timing.spans[1].1;
        let overlap = first_text < timing.spans[0].1;
        let text = first
            .rows
            .iter()
            .enumerate()
            .map(|(i, row)| {
                if i == 1 && overlap {
                    format!("{} {} at {first_text} ms", row[0], row[1])
                } else {
                    format!("{} {}", row[0], row[1])
                }
            })
            .collect::<Vec<_>>()
            .join("; ");
        card.blocks[0] = PanelBlock::Text(TextBlock { text });
        if let Some(values) = earlier.filter(|v| !v.is_empty()) {
            let totals = values
                .iter()
                .map(u32::to_string)
                .collect::<Vec<_>>()
                .join(", ");
            card.blocks[1] = PanelBlock::Text(TextBlock {
                text: format!("Earlier replies, newest first (ms): {totals}"),
            });
        }
        Some(card.blocks.len())
    }
}
