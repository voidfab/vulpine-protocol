//! The timing table convention inside an ordinary card.v1. Never guess units
//! from the card title, or give part of an unfamiliar table a different meaning.

use crate::{render_limits, TableSpec};

const COLUMNS: [&str; 6] = ["Phase", "p50", "p90", "p50 budget", "p90 budget", "Samples"];

/// One comparison in milliseconds. None means no reading, never a fast zero.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reading {
    pub observed: Option<u32>,
    pub budget: u32,
}

impl Reading {
    fn parse(value: &str, budget: &str) -> Option<Self> {
        let observed = match value {
            "—" => None,
            _ => Some(number(value.strip_suffix(" ms")?)?),
        };
        Some(Self {
            observed,
            budget: number(budget.strip_suffix(" ms")?)?,
        })
    }

    fn words(self) -> String {
        self.observed
            .map_or_else(|| "—".into(), |ms| ms.to_string())
    }
}

fn number(text: &str) -> Option<u32> {
    if !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Phase<'a> {
    pub name: &'a str,
    pub p50: Reading,
    pub p90: Reading,
    pub samples: u32,
}

impl Phase<'_> {
    fn valid(&self) -> bool {
        !self.name.trim().is_empty()
            && self
                .p50
                .observed
                .zip(self.p90.observed)
                .is_none_or(|(a, b)| a <= b)
            && (self.samples == 0) == (self.p50.observed.is_none() && self.p90.observed.is_none())
    }

    /// Keep both comparisons even when the usual labels would push the
    /// slower measurement past the table projection's 80-character cut.
    pub(super) fn compact(&self) -> String {
        let pair = |label: &str, r: Reading| {
            let value = r
                .observed
                .map_or_else(|| "—".into(), |ms| format!("{ms} ms"));
            format!("{label} {value} · {label} budget {} ms", r.budget)
        };
        let text = format!(
            "{} · {} · n {}",
            pair("p50", self.p50),
            pair("p90", self.p90),
            self.samples,
        );
        if text.chars().count() <= render_limits::CELL_MAX {
            return text;
        }
        format!(
            "ms / budget: p50 {}/{} p90 {}/{} n {}",
            self.p50.words(),
            self.p50.budget,
            self.p90.words(),
            self.p90.budget,
            self.samples
        )
    }
}

/// Only recognize a whole projection. A generic `item, value` table, even
/// one with a Finding row, should not acquire a timing title or units.
pub fn is_projection(table: &TableSpec) -> bool {
    if table.columns != ["item", "value"] {
        return false;
    }
    let mut rows = table.rows.as_slice();
    for heading in ["Finding", "Continued"] {
        let Some((first, tail)) = rows.split_first() else {
            return false;
        };
        if !matches!(first.as_slice(), [key, value] if key == heading && !value.trim().is_empty() && projected_phase(key, value).is_none())
        {
            break;
        }
        rows = tail;
    }
    !rows.is_empty()
        && rows.iter().all(
            |row| matches!(row.as_slice(), [key, value] if projected_phase(key, value).is_some()),
        )
}

/// Recover both comparison pairs for line breaking, without losing the
/// table's original labels or conflating absent measurements with zero.
pub fn projected_phase<'a>(name: &'a str, value: &str) -> Option<Phase<'a>> {
    let (pairs, samples) = value.rsplit_once(" n ")?;
    let (p50, p90) = if let Some(short) = pairs.strip_prefix("ms / budget: p50 ") {
        let (a, b) = short.split_once(" p90 ")?;
        let read = |s: &str| {
            let (n, budget) = s.split_once('/')?;
            Some(Reading {
                observed: if n == "—" { None } else { Some(number(n)?) },
                budget: number(budget)?,
            })
        };
        (read(a)?, read(b)?)
    } else {
        let (a, b) = pairs
            .strip_prefix("p50 ")?
            .strip_suffix(" ·")?
            .split_once(" · p90 ")?;
        let (p50, goal50) = a.split_once(" · p50 budget ")?;
        let (p90, goal90) = b.split_once(" · p90 budget ")?;
        (Reading::parse(p50, goal50)?, Reading::parse(p90, goal90)?)
    };
    let phase = Phase {
        name,
        p50,
        p90,
        samples: number(samples)?,
    };
    (phase.valid() && phase.compact() == value).then_some(phase)
}

/// The receiving window may wrap a projected table back into a one-block
/// card. Never crowd out a phase, nor show half of the spoken finding.
pub(super) fn finding(summary: &str, occupied: usize) -> Option<(&str, Option<&str>)> {
    let room = render_limits::CARD_TABLE_ROWS_MAX.saturating_sub(occupied);
    let length = summary.chars().count();
    let max = render_limits::CELL_MAX;
    if length <= max {
        return (room > 0).then_some((summary, None));
    }
    if room < 2 {
        return None;
    }
    let split = summary
        .char_indices()
        .take(max + 1)
        .filter(|(_, ch)| ch.is_whitespace())
        .map(|(i, _)| i)
        .last()?;
    let rest = summary[split..].trim_start();
    (rest.chars().count() <= max && split > 0).then_some((&summary[..split], Some(rest)))
}

/// Read the complete, canonical six-column table or leave it to the generic drawer.
pub fn phases(table: &TableSpec) -> Option<Vec<Phase<'_>>> {
    if table.columns != COLUMNS || table.rows.is_empty() {
        return None;
    }
    table
        .rows
        .iter()
        .map(|row| {
            let [name, usual, slow, usual_goal, slow_goal, count] = row.as_slice() else {
                return None;
            };
            let p50 = Reading::parse(usual, usual_goal)?;
            let p90 = Reading::parse(slow, slow_goal)?;
            let samples = number(count)?;
            let phase = Phase {
                name,
                p50,
                p90,
                samples,
            };
            phase.valid().then_some(phase)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_timing_summary_wraps_without_losing_units_or_a_phase() {
        let sentence = format!("{} 700 ms over its budget.", "測".repeat(70));
        let (first, second) = finding(&sentence, 10).unwrap();
        assert_eq!(format!("{first} {}", second.unwrap()), sentence);
        assert!(finding(&sentence, 11).is_none());
        assert!(finding("Late.", 12).is_none());
    }

    #[test]
    fn compact_timing_preserves_maximum_values_and_count() {
        let reading = Reading {
            observed: Some(u32::MAX),
            budget: u32::MAX,
        };
        let text = Phase {
            name: "Paint",
            p50: reading,
            p90: reading,
            samples: u32::MAX,
        }
        .compact();
        assert!(text.chars().count() <= render_limits::CELL_MAX);
        assert_eq!(projected_phase("Paint", &text).unwrap().p90, reading);
        assert_eq!(text.matches("4294967295").count(), 5);
        assert!(
            text.contains("p50")
                && text.contains("p90")
                && text.contains("ms")
                && text.contains("budget")
        );
    }
}
