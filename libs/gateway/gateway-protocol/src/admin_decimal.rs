use std::fmt;

use serde::{de, Deserialize, Deserializer, Serialize, Serializer};
use ts_rs::TS;

/// Lossless JavaScript-facing transport for Admin-owned `u64` values.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, TS)]
#[ts(as = "String")]
pub struct AdminDecimalU64(u64);

impl AdminDecimalU64 {
    pub const fn get(self) -> u64 {
        self.0
    }
}

impl From<u64> for AdminDecimalU64 {
    fn from(value: u64) -> Self {
        Self(value)
    }
}

impl Serialize for AdminDecimalU64 {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&self.0.to_string())
    }
}

impl<'de> Deserialize<'de> for AdminDecimalU64 {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct CanonicalDecimalVisitor;

        impl de::Visitor<'_> for CanonicalDecimalVisitor {
            type Value = AdminDecimalU64;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a canonical unsigned decimal string")
            }

            fn visit_str<E>(self, value: &str) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                let canonical = value == "0"
                    || (value.as_bytes().first().is_some_and(u8::is_ascii_digit)
                        && !value.starts_with('0')
                        && value.bytes().all(|byte| byte.is_ascii_digit()));
                if !canonical {
                    return Err(E::custom(
                        "Admin u64 must use canonical unsigned decimal text",
                    ));
                }
                value.parse::<u64>().map(AdminDecimalU64).map_err(E::custom)
            }
        }

        deserializer.deserialize_str(CanonicalDecimalVisitor)
    }
}

/// The JSON Schema says what the wire carries, a canonical unsigned decimal string (the serde
/// impls above), not the `u64` inside.
#[cfg(feature = "json-schema")]
impl schemars::JsonSchema for AdminDecimalU64 {
    fn schema_name() -> String {
        "AdminDecimalU64".to_owned()
    }

    fn json_schema(_: &mut schemars::gen::SchemaGenerator) -> schemars::schema::Schema {
        schemars::schema::SchemaObject {
            instance_type: Some(schemars::schema::InstanceType::String.into()),
            string: Some(Box::new(schemars::schema::StringValidation {
                pattern: Some("^(0|[1-9][0-9]{0,19})$".to_owned()),
                ..Default::default()
            })),
            ..Default::default()
        }
        .into()
    }
}
