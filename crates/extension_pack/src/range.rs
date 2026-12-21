//! Contract ranges (`>= 1.0, < 2`) and pack versions (`x.y.z`), semver per contract.
//!
//! A range is exactly `>= <major>.<minor>, < <upper major>`: it opens at a minor and closes before a major, the only
//! shape a component may declare. This build speaks one `major.minor` per contract
//! ([`THIS_BUILD_SPEAKS`]); a range is spoken when the build's version is at or above the range's floor and its major
//! is below the range's ceiling.

/// A parsed range: `>= major.minor, < upper`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Range {
    pub major: u64,
    pub minor: u64,
    pub upper: u64,
}

impl Range {
    /// Parse `>= 1.0, < 2`. Anything else (other spacing, a patch, another operator) is `None`.
    pub fn parse(text: &str) -> Option<Self> {
        let rest = text.strip_prefix(">= ")?;
        let (floor, upper) = rest.split_once(", < ")?;
        let (major, minor) = floor.split_once('.')?;
        let range = Self {
            major: number(major)?,
            minor: number(minor)?,
            upper: number(upper)?,
        };
        (range.upper > range.major).then_some(range)
    }

    /// Does a `major.minor` fall inside the range?
    pub fn admits(&self, have: (u64, u64)) -> bool {
        (self.major, self.minor) <= have && have.0 < self.upper
    }
}

/// The extension contracts this build speaks, `name -> (major, minor)`. `voice-profile-manifest`, `avatar-asset` and
/// `look` are absent on purpose: nothing in the gateway reads them yet, so a component speaking them installs `held`.
/// The gateway's `hello` advertises the same table.
pub const THIS_BUILD_SPEAKS: [(&str, (u64, u64)); 11] = [
    ("hardpoint.stt", (1, 0)),
    ("hardpoint.tts", (1, 0)),
    ("hardpoint.decision", (1, 0)),
    ("hardpoint.wake", (1, 0)),
    ("hardpoint.brain", (1, 0)),
    ("hooks", (1, 0)),
    ("tool", (1, 0)),
    ("skill", (1, 0)),
    ("tool-pack", (1, 0)),
    ("panel-card", (1, 0)),
    ("pi", (1, 4)),
];

/// Parse a semver `x.y.z` (digits only, no leading zero but a lone `0`).
pub fn parse_semver(version: &str) -> Option<(u64, u64, u64)> {
    let mut parts = version.split('.');
    let triple = (
        number(parts.next()?)?,
        number(parts.next()?)?,
        number(parts.next()?)?,
    );
    parts.next().is_none().then_some(triple)
}

fn number(part: &str) -> Option<u64> {
    let digits = !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    let no_lead = part == "0" || !part.starts_with('0');
    if digits && no_lead {
        part.parse().ok()
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_parse_only_in_the_one_shape() {
        assert_eq!(
            Range::parse(">= 1.4, < 2"),
            Some(Range {
                major: 1,
                minor: 4,
                upper: 2
            })
        );
        for bad in [
            ">=1.0, < 2",
            ">= 1.0,< 2",
            ">= 1, < 2",
            ">= 1.0.0, < 2",
            "^1.0",
            ">= 2.0, < 2",
            ">= 01.0, < 2",
            "",
        ] {
            assert_eq!(Range::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn admits_from_the_floor_to_below_the_ceiling() {
        let r = Range::parse(">= 1.4, < 2").unwrap();
        assert!(r.admits((1, 4)));
        assert!(r.admits((1, 9)));
        assert!(!r.admits((1, 3)));
        assert!(!r.admits((2, 0)));
    }

    #[test]
    fn semver_is_three_plain_numbers() {
        assert_eq!(parse_semver("0.1.0"), Some((0, 1, 0)));
        for bad in ["1.0", "1.0.0.0", "1.0.0-rc1", "01.0.0", "a.b.c", ""] {
            assert_eq!(parse_semver(bad), None, "{bad}");
        }
    }
}
