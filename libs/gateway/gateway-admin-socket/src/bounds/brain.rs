//! The Brain section's lanes and roster bound.

/// The most pooled pis the roster keeps (the oldest stopped row goes first).
pub const MAX_ROSTER_PIS: usize = 32;

/// Which part of the gateway launched a pi.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BrainLane {
    /// The pooled brain a session talks to.
    Pooled,
    /// A background-work attempt (the remote or the compact lane).
    Background,
    /// A tidy pass (the transcript cleanup's one-shot pi).
    Tidy,
    /// A model warmup (`--print --no-session`, fire and forget).
    Warmup,
}

impl BrainLane {
    pub const ALL: [BrainLane; 4] = [Self::Pooled, Self::Background, Self::Tidy, Self::Warmup];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pooled => "pooled",
            Self::Background => "background",
            Self::Tidy => "tidy",
            Self::Warmup => "warmup",
        }
    }

    /// The lane's slot in the roster's per-lane counts (the order of [`Self::ALL`]).
    pub fn index(self) -> usize {
        match self {
            Self::Pooled => 0,
            Self::Background => 1,
            Self::Tidy => 2,
            Self::Warmup => 3,
        }
    }
}
