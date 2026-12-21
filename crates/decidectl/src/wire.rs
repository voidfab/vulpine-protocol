//! The wire's key order. decision.v1 says a choice question's
//! options are a map; to a language model the ORDER of that map is part of
//! the question (a model can change its pick when the options are reordered). Every
//! measured run asks in the pack's order, so the live wire must too.
//!
//! serde_json here is built without `preserve_order` — turning the feature on
//! would reorder every JSON object every crate in the gateway's build writes —
//! so a `Value` keeps its keys sorted and the order has to come from
//! elsewhere: a [`KeyOrder`] tree read from the pack file itself (or from a
//! caller's own request line), applied when the body is serialised. A key
//! the tree does not name goes after the named ones, alphabetically; the body
//! is the same JSON value whatever the order.

use std::borrow::Cow;
use std::collections::HashSet;
use std::fmt;

use serde::de::{self, Deserialize, Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde::ser::{Serialize, SerializeMap, SerializeSeq, Serializer};
use serde_json::Value;
use vulpine_protocol::DecisionRequest;

/// The order a JSON document's object keys were written in, as a tree: each
/// named key with the order of the object under it. Arrays keep their own
/// order and carry none.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct KeyOrder {
    keys: Vec<(String, KeyOrder)>,
}

impl KeyOrder {
    pub(crate) fn leaf() -> Self {
        KeyOrder::default()
    }

    pub(crate) fn of(keys: impl IntoIterator<Item = (String, KeyOrder)>) -> Self {
        let mut order = KeyOrder::default();
        for (key, child) in keys {
            order.push(key, child);
        }
        order
    }

    pub(crate) fn names(&self) -> impl Iterator<Item = &str> {
        self.keys.iter().map(|(k, _)| k.as_str())
    }

    pub(crate) fn child(&self, key: &str) -> Option<&KeyOrder> {
        self.keys.iter().find(|(k, _)| k == key).map(|(_, c)| c)
    }

    fn child_mut(&mut self, key: &str) -> Option<&mut KeyOrder> {
        self.keys.iter_mut().find(|(k, _)| k == key).map(|(_, c)| c)
    }

    /// Append `key` (a repeated key keeps its first place and is not
    /// written twice).
    pub(crate) fn push(&mut self, key: String, child: KeyOrder) {
        if self.child(&key).is_none() {
            self.keys.push((key, child));
        }
    }
}

impl<'de> Deserialize<'de> for KeyOrder {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct OrderVisitor;
        impl<'de> Visitor<'de> for OrderVisitor {
            type Value = KeyOrder;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("any JSON value")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<KeyOrder, A::Error> {
                let mut order = KeyOrder::default();
                let mut seen = HashSet::new();
                while let Some(key) = map.next_key::<String>()? {
                    let child = map.next_value::<KeyOrder>()?;
                    if seen.insert(key.clone()) {
                        order.keys.push((key, child));
                    }
                }
                Ok(order)
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<KeyOrder, A::Error> {
                while seq.next_element::<IgnoredAny>()?.is_some() {}
                Ok(KeyOrder::leaf())
            }
            fn visit_bool<E: de::Error>(self, _: bool) -> Result<KeyOrder, E> {
                Ok(KeyOrder::leaf())
            }
            fn visit_i64<E: de::Error>(self, _: i64) -> Result<KeyOrder, E> {
                Ok(KeyOrder::leaf())
            }
            fn visit_u64<E: de::Error>(self, _: u64) -> Result<KeyOrder, E> {
                Ok(KeyOrder::leaf())
            }
            fn visit_f64<E: de::Error>(self, _: f64) -> Result<KeyOrder, E> {
                Ok(KeyOrder::leaf())
            }
            fn visit_str<E: de::Error>(self, _: &str) -> Result<KeyOrder, E> {
                Ok(KeyOrder::leaf())
            }
            fn visit_unit<E: de::Error>(self) -> Result<KeyOrder, E> {
                Ok(KeyOrder::leaf())
            }
        }
        deserializer.deserialize_any(OrderVisitor)
    }
}

/// The key order a request body is written in. [`WireOrder::alpha`] (the
/// default) is the old wire, byte for byte; [`crate::Pack::wire_order`] is
/// the pack's (the order every receipt asked in); [`WireOrder::of_request`]
/// is a caller's own request line's.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WireOrder {
    /// `None`: the alphabet (serde_json's own output).
    tree: Option<KeyOrder>,
    /// Questions whose options are this request's devices in view
    /// (`criteria_from: state.devices…`): ordered as `state.devices` lists
    /// them, then `none` — as the scorer's `device_options` builds them.
    device_questions: Vec<String>,
}

impl WireOrder {
    /// Every object's keys sorted: the wire before.
    pub fn alpha() -> Self {
        WireOrder::default()
    }

    /// The order a caller wrote its own request in (the `decidectl` adapter
    /// keeps its stdin line's order). `text` is the request's JSON.
    pub fn of_request(text: &str) -> Result<Self, String> {
        let tree: KeyOrder =
            serde_json::from_str(text).map_err(|e| format!("the request is not JSON: {e}"))?;
        Ok(WireOrder {
            tree: Some(tree),
            device_questions: Vec::new(),
        })
    }

    /// The order of the `request` object in one adapter line
    /// (`{"id", "request", "request_id"}`), as the caller wrote it.
    pub fn of_request_line(line: &str) -> Result<Self, String> {
        let tree: KeyOrder =
            serde_json::from_str(line).map_err(|e| format!("the line is not JSON: {e}"))?;
        Ok(WireOrder {
            tree: Some(tree.child("request").cloned().unwrap_or_default()),
            device_questions: Vec::new(),
        })
    }

    pub(crate) fn from_tree(tree: KeyOrder, device_questions: Vec<String>) -> Self {
        WireOrder {
            tree: Some(tree),
            device_questions,
        }
    }

    /// Whether this is the old alphabetical wire.
    pub fn is_alpha(&self) -> bool {
        self.tree.is_none()
    }

    /// The receipts' name for this order: `pack` or `alpha` (the
    /// `criteria_order` field).
    pub fn name(&self) -> &'static str {
        if self.is_alpha() {
            "alpha"
        } else {
            "pack"
        }
    }

    /// The tree for one request: the device questions' options follow this
    /// request's devices in view.
    fn tree_for<'a>(&'a self, request: &DecisionRequest) -> Option<Cow<'a, KeyOrder>> {
        let tree = self.tree.as_ref()?;
        let asked: Vec<&String> = self
            .device_questions
            .iter()
            .filter(|q| request.questions.contains_key(*q))
            .collect();
        if asked.is_empty() {
            return Some(Cow::Borrowed(tree));
        }
        let lines: Vec<&str> = request
            .state
            .get("devices")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        let mut tree = tree.clone();
        for qid in asked {
            let Some(Value::Object(options)) = &request.questions[qid].criteria else {
                continue;
            };
            let mut order = KeyOrder::default();
            for line in &lines {
                if let Some(id) = options
                    .keys()
                    .filter(|id| {
                        line.strip_prefix(id.as_str())
                            .is_some_and(|rest| rest.starts_with(": "))
                    })
                    .max_by_key(|id| id.len())
                {
                    order.push(id.clone(), KeyOrder::leaf());
                }
            }
            order.push("none".to_string(), KeyOrder::leaf());
            let question = match tree.child_mut("questions").and_then(|q| q.child_mut(qid)) {
                Some(question) => question,
                None => continue,
            };
            match question.child_mut("criteria") {
                Some(criteria) => *criteria = order,
                None => question.push("criteria".to_string(), order),
            }
        }
        Some(Cow::Owned(tree))
    }
}

/// `value`, written with `order`'s keys first (in its order), the rest after
/// them alphabetically.
struct Ordered<'a> {
    value: &'a Value,
    order: Option<&'a KeyOrder>,
}

impl Serialize for Ordered<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self.value {
            Value::Object(map) => {
                let mut out = serializer.serialize_map(Some(map.len()))?;
                let mut emitted: HashSet<&str> = HashSet::new();
                if let Some(order) = self.order {
                    for (key, child) in &order.keys {
                        if let Some(value) = map.get(key) {
                            emitted.insert(key.as_str());
                            out.serialize_entry(
                                key,
                                &Ordered {
                                    value,
                                    order: Some(child),
                                },
                            )?;
                        }
                    }
                }
                for (key, value) in map {
                    if emitted.contains(key.as_str()) {
                        continue;
                    }
                    out.serialize_entry(key, &Ordered { value, order: None })?;
                }
                out.end()
            }
            Value::Array(items) => {
                let mut out = serializer.serialize_seq(Some(items.len()))?;
                for value in items {
                    out.serialize_element(&Ordered { value, order: None })?;
                }
                out.end()
            }
            other => other.serialize(serializer),
        }
    }
}

/// The request body as it goes on the wire, in `order`. The JSON value is
/// the request's whatever the order; [`WireOrder::alpha`] is
/// `serde_json::to_vec(request)` exactly.
pub fn wire_body(request: &DecisionRequest, order: &WireOrder) -> Result<Vec<u8>, String> {
    let Some(tree) = order.tree_for(request) else {
        return serde_json::to_vec(request).map_err(|e| e.to_string());
    };
    let value = serde_json::to_value(request).map_err(|e| e.to_string())?;
    serde_json::to_vec(&Ordered {
        value: &value,
        order: Some(&tree),
    })
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tree_keeps_the_written_order_and_a_repeat_once() {
        let tree: KeyOrder =
            serde_json::from_str(r#"{"b": {"z": 1, "a": [1, {"q": 2}]}, "a": null, "b": 3}"#)
                .unwrap();
        assert_eq!(tree.names().collect::<Vec<_>>(), ["b", "a"]);
        assert_eq!(
            tree.child("b").unwrap().names().collect::<Vec<_>>(),
            ["z", "a"]
        );
    }

    #[test]
    fn unnamed_keys_go_after_the_named_ones_alphabetically() {
        let order: KeyOrder = serde_json::from_str(r#"{"c": 0, "a": 0}"#).unwrap();
        let value: Value =
            serde_json::from_str(r#"{"a": 1, "b": 2, "c": 3, "d": [{"y": 1, "x": 2}]}"#).unwrap();
        let text = serde_json::to_string(&Ordered {
            value: &value,
            order: Some(&order),
        })
        .unwrap();
        assert_eq!(text, r#"{"c":3,"a":1,"b":2,"d":[{"x":2,"y":1}]}"#);
    }
}
