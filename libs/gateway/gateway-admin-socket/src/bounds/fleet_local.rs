//! The Fleet section's host-fact bounds.

pub const ROLLS_SHOWN: usize = 5;

pub const ROLL_STEPS_MAX: usize = 12;

pub const ROUTES_MAX: usize = 16;

pub const BAKES_MAX: usize = 8;

/// At most this many away-doctor rows (one per host).
pub const AWAY_DOCTOR_MAX: usize = 8;

/// The doctor's token words (paths.py `token_probe`).
pub const AWAY_TOKEN_WORDS: [&str; 3] = ["valid", "expired", "unknown"];

/// The doctor's socket words (paths.py `socket_state`).
pub const AWAY_MASTER_WORDS: [&str; 4] = ["master running", "no master", "absent", "none"];

/// One plain host name, as paths.py's away-status
/// host rule takes it (`[A-Za-z0-9][A-Za-z0-9_-]{0,39}`).
pub fn plain_host_name(word: &str) -> bool {
    let mut chars = word.chars();
    word.len() <= 40
        && chars.next().is_some_and(|c| c.is_ascii_alphanumeric())
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}
