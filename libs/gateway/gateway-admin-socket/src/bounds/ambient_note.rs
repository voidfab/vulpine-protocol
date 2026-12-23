//! The ambient room note's closed table and the Admin row's words; the gateway builds the note
//! from them.

use serde::Serialize;

/// Windows kept: 10 s at the sidecar's 0.75 s hop is 14; the cap only
/// bounds a session whose commits are far apart.
pub const RING_CAP: usize = 48;

/// The closed vocabulary's groups.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SoundGroup {
    Media,
    Appliance,
    Alert,
    Animal,
}

impl SoundGroup {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Media => "media",
            Self::Appliance => "appliance",
            Self::Alert => "alert",
            Self::Animal => "animal",
        }
    }
}

/// One row of the closed table: a SoundAnalysis identifier, its group, the
/// phrase the note would say and the short noun (the Admin label's word,
/// and the narration guard's noun set in the gateway). The persistence rule counts
/// each class on its own; classes that pass with one phrase are one sound.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SoundClass {
    pub class: &'static str,
    pub group: SoundGroup,
    pub phrase: &'static str,
    pub noun: &'static str,
}

pub const fn sound(
    class: &'static str,
    group: SoundGroup,
    phrase: &'static str,
    noun: &'static str,
) -> SoundClass {
    SoundClass {
        class,
        group,
        phrase,
        noun,
    }
}

/// The closed class → group map. Every
/// identifier outside it is never named. Order breaks ties.
pub const SOUND_TABLE: &[SoundClass] = &[
    sound("music", SoundGroup::Media, "music is playing", "music"),
    sound(
        "mechanical_fan",
        SoundGroup::Appliance,
        "a fan is running",
        "fan",
    ),
    sound(
        "vacuum_cleaner",
        SoundGroup::Appliance,
        "a vacuum is running",
        "vacuum",
    ),
    sound(
        "water_tap_faucet",
        SoundGroup::Appliance,
        "water is running",
        "water",
    ),
    sound(
        "sink_filling_washing",
        SoundGroup::Appliance,
        "water is running",
        "water",
    ),
    sound(
        "bathtub_filling_washing",
        SoundGroup::Appliance,
        "water is running",
        "water",
    ),
    sound(
        "air_conditioner",
        SoundGroup::Appliance,
        "an appliance is running",
        "appliance",
    ),
    sound(
        "microwave_oven",
        SoundGroup::Appliance,
        "an appliance is running",
        "appliance",
    ),
    sound(
        "blender",
        SoundGroup::Appliance,
        "an appliance is running",
        "appliance",
    ),
    sound("beep", SoundGroup::Alert, "a beeping sound", "beeping"),
    sound(
        "alarm_clock",
        SoundGroup::Alert,
        "an alarm is sounding",
        "alarm",
    ),
    sound(
        "smoke_detector",
        SoundGroup::Alert,
        "an alarm is sounding",
        "alarm",
    ),
    sound("dog", SoundGroup::Animal, "a dog is barking", "dog"),
    sound("dog_bark", SoundGroup::Animal, "a dog is barking", "dog"),
    sound("dog_bow_wow", SoundGroup::Animal, "a dog is barking", "dog"),
];

/// The table row for a SoundAnalysis identifier, if it is in the table.
pub fn table_entry(class: &str) -> Option<&'static SoundClass> {
    SOUND_TABLE.iter().find(|entry| entry.class == class)
}

/// The row's `tv_source` when the TV phrase is in the note.
pub const TV_SOURCE_HOME_ASSISTANT: &str = "home_assistant";

/// The reasons a note was not carried, in the Admin's order.
pub const NOTE_REASONS: &[&str] = &[
    "inform_brain_off",
    "loadout_off",
    "no_room",
    "too_few_windows",
    "nothing_passed",
    "sidecar_unavailable",
];

/// The Admin row's bound on a window count: the ring never holds more.
pub const MAX_ADMIN_WINDOWS: u32 = RING_CAP as u32;

/// A room label the Admin may show: 1–32 portable characters (the
/// channel row's rule), never an address.
pub fn admin_room_is_portable(room: &str) -> bool {
    !room.is_empty()
        && room.len() <= 32
        && room
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b' '))
}

/// A group word of the closed table.
pub fn admin_group_is_known(group: &str) -> bool {
    [
        SoundGroup::Media,
        SoundGroup::Appliance,
        SoundGroup::Alert,
        SoundGroup::Animal,
    ]
    .iter()
    .any(|known| known.as_str() == group)
}
