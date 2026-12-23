//! The operator-affect section's closed cue list and receipt bounds.

/// The closed cue list (the only cues a row may name). The row names them by
/// [`Cue::as_str`]; nothing else ever enters `cues`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Cue {
    /// The commit opens with a negation: "no", "not that", "that's not what
    /// I said", "again", "I said".
    Negation,
    /// The commit repeats the previous one (token Jaccard ≥ 0.6).
    Repeat,
    /// The same routed gateway verb within 20 s (`verb_tier`, `routed`).
    VerbRetry,
    /// `barge_in_received`.
    BargeIn,
    /// `turn_interrupted`.
    TurnInterrupted,
    /// `follow_up_refused`.
    FollowUpRefused,
    /// `stt_final_dropped` with reason `foreign_cohort`.
    ForeignCohort,
    /// A brain tool error (`brain_tool_error`, pi's `pi_tool_error`).
    ToolError,
    /// A refused gateway verb (`home_verb_unavailable`,
    /// `home_undo_unavailable`, `dictation_unavailable`, `guard_denied`).
    VerbRefused,
    /// A `tool_receipt` with `ok: false`.
    ToolReceiptFailed,
}

impl Cue {
    /// Every cue, in the list's order.
    pub const ALL: [Cue; 10] = [
        Cue::Negation,
        Cue::Repeat,
        Cue::VerbRetry,
        Cue::BargeIn,
        Cue::TurnInterrupted,
        Cue::FollowUpRefused,
        Cue::ForeignCohort,
        Cue::ToolError,
        Cue::VerbRefused,
        Cue::ToolReceiptFailed,
    ];

    /// The cue a name stands for; `None` for any word off the list.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|cue| cue.as_str() == name)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Cue::Negation => "negation",
            Cue::Repeat => "repeat",
            Cue::VerbRetry => "verb_retry",
            Cue::BargeIn => "barge_in",
            Cue::TurnInterrupted => "turn_interrupted",
            Cue::FollowUpRefused => "follow_up_refused",
            Cue::ForeignCohort => "foreign_cohort",
            Cue::ToolError => "tool_error",
            Cue::VerbRefused => "verb_refused",
            Cue::ToolReceiptFailed => "tool_receipt_failed",
        }
    }

    /// The score's weights. `score` = the sum over every cue occurrence in
    /// the three-turn window of its weight. A repeat, a retried verb and a
    /// failed tool say most plainly that something did not work (2); a
    /// negation, a barge, an interruption, a refused follow-up, a foreign
    /// cohort drop and a refused verb are each weaker alone (1). With the
    /// default `friction_threshold = 3` one strong and one weak cue, or
    /// three weak ones, make friction.
    pub fn weight(self) -> u32 {
        match self {
            Cue::Repeat | Cue::VerbRetry | Cue::ToolError | Cue::ToolReceiptFailed => 2,
            Cue::Negation
            | Cue::BargeIn
            | Cue::TurnInterrupted
            | Cue::FollowUpRefused
            | Cue::ForeignCohort
            | Cue::VerbRefused => 1,
        }
    }
}

/// The tool name's byte bound on the socket.
pub const MAX_TOOL_CHARS: usize = 96;

pub fn is_iso_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 10
        && bytes.iter().enumerate().all(|(index, byte)| match index {
            4 | 7 => *byte == b'-',
            _ => byte.is_ascii_digit(),
        })
}

pub fn validate_operator_affect(
    affect: &vulpine_protocol::AdminOperatorAffect,
) -> anyhow::Result<()> {
    if !affect.opt_in {
        if affect.opted_in_at_ms.is_some()
            || affect.paused.is_some()
            || affect.receipt_state.is_some()
            || affect.receipt.is_some()
            || affect.friction.is_some()
            || affect.effort_histogram.is_some()
        {
            anyhow::bail!("Admin operator affect carries evidence while opted out");
        }
        return Ok(());
    }
    if let Some(hist) = affect.effort_histogram.as_ref() {
        let sum = u64::from(hist.counts.whispered)
            .saturating_add(u64::from(hist.counts.soft))
            .saturating_add(u64::from(hist.counts.normal))
            .saturating_add(u64::from(hist.counts.raised));
        if sum != u64::from(hist.total) || hist.lombard_count > hist.counts.raised {
            anyhow::bail!("Admin operator affect effort histogram exceeds bounds");
        }
    }
    if let Some(friction) = affect.friction.as_ref() {
        let mut seen = std::collections::BTreeSet::new();
        if friction.today > friction.last_7d
            || friction.top_cues.len() > 3
            || friction.top_cues.iter().any(|cue| {
                cue.n == 0
                    || cue.n > friction.last_7d
                    || Cue::from_name(&cue.cue).is_none()
                    || !seen.insert(cue.cue.as_str())
            })
            || (friction.last_7d == 0
                && (friction.last_at_ms.is_some() || !friction.top_cues.is_empty()))
        {
            anyhow::bail!("Admin operator affect friction exceeds bounds");
        }
    }
    match (affect.receipt_state.as_deref(), affect.receipt.as_ref()) {
        (Some("missing" | "unreadable"), None) => {}
        (None, Some(receipt)) => {
            let medians = [
                receipt.chars_per_s,
                receipt.pause_mean_ms,
                receipt.monoloudness_db,
                receipt.monotony_st,
            ];
            if !is_iso_date(&receipt.date)
                || receipt.tool.is_empty()
                || receipt.tool.len() > MAX_TOOL_CHARS
                || receipt.tool.contains('/')
                || super::super::sensitive::sensitive_admin_text(&receipt.tool)
                || receipt.beyond_2_n > receipt.beyond_2_of
                || medians.iter().flatten().any(|value| !value.is_finite())
            {
                anyhow::bail!("Admin operator affect receipt exceeds bounds");
            }
        }
        _ => anyhow::bail!("Admin operator affect receipt state is invalid"),
    }
    Ok(())
}
