//! The Enrollment row's closed words and bounds.

pub const MAX_SECONDS: u32 = 60;

/// A capture of `MAX_SECONDS` holds at most this many windows.
pub const MAX_WINDOWS: u32 = MAX_SECONDS * 2 / 3;

/// The Enrollment row's state word.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnrollState {
    Idle,
    Capturing,
    Embedded,
    Discarded,
    Refused,
}

impl EnrollState {
    pub const ALL: [Self; 5] = [
        Self::Idle,
        Self::Capturing,
        Self::Embedded,
        Self::Discarded,
        Self::Refused,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Capturing => "capturing",
            Self::Embedded => "embedded",
            Self::Discarded => "discarded",
            Self::Refused => "refused",
        }
    }

    pub fn from_word(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|state| state.as_str() == word)
    }
}

/// Why a start was refused or a capture ended without a profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnrollReason {
    SwitchOff,
    NotVoiceOwner,
    InjectChannel,
    AssetsUnavailable,
    Busy,
    BadSeconds,
    TooLittleSpeech,
    EmbedFailed,
    WriteFailed,
    OwnerChanged,
    OperatorDiscarded,
}

impl EnrollReason {
    pub const ALL: [Self; 11] = [
        Self::SwitchOff,
        Self::NotVoiceOwner,
        Self::InjectChannel,
        Self::AssetsUnavailable,
        Self::Busy,
        Self::BadSeconds,
        Self::TooLittleSpeech,
        Self::EmbedFailed,
        Self::WriteFailed,
        Self::OwnerChanged,
        Self::OperatorDiscarded,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::SwitchOff => "switch_off",
            Self::NotVoiceOwner => "not_voice_owner",
            Self::InjectChannel => "inject_channel",
            Self::AssetsUnavailable => "assets_unavailable",
            Self::Busy => "busy",
            Self::BadSeconds => "bad_seconds",
            Self::TooLittleSpeech => "too_little_speech",
            Self::EmbedFailed => "embed_failed",
            Self::WriteFailed => "write_failed",
            Self::OwnerChanged => "owner_changed",
            Self::OperatorDiscarded => "operator_discarded",
        }
    }

    pub fn from_word(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|reason| reason.as_str() == word)
    }

    /// What `vulpine-glyphctl enroll` prints beside the code.
    pub fn message(self) -> &'static str {
        match self {
            Self::SwitchOff => "[speaker] enrollment_from_mic is off",
            Self::NotVoiceOwner => "this connection is not the operator's voice owner",
            Self::InjectChannel => "an inject span is open: enrollment hears only the live mic",
            Self::AssetsUnavailable => "the speaker embedder is not loaded on this gateway",
            Self::Busy => "an enrollment is already capturing on this session",
            Self::BadSeconds => "seconds must be a whole number from 10 to 60",
            Self::TooLittleSpeech => "too little speech was heard; nothing was written",
            Self::EmbedFailed => "the embedder failed on every window; nothing was written",
            Self::WriteFailed => "the profile file could not be written",
            Self::OwnerChanged => "the voice owner changed during the capture",
            Self::OperatorDiscarded => "discarded",
        }
    }
}
