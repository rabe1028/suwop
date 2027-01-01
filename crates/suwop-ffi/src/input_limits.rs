//! A scan reply has a stricter budget than an ordinary network response.
use serde::{
    Deserialize, Deserializer,
    de::{self, DeserializeSeed, IgnoredAny, MapAccess, Visitor},
};
use serde_json::Value;
use std::{collections::BTreeSet, fmt};

pub const QUERY_RESPONSE: usize = 256 * 1024;
pub fn query_bytes(kind: u32) -> usize {
    match kind {
        31 => 128,
        1 | 2 | 29 | 30 | 32..=34 => 16 * 1024,
        3 | 6 | 8 | 9 | 13..=15 | 17 | 19..=28 | 35 | 43..=45 => 32 * 1024,
        4 => 12 * 1024,
        5 | 10 => 128 * 1024,
        7 | 11 | 12 | 16 | 18 | 40..=42 | 50 => 256,
        _ => 0,
    }
}

const ORDINARY: usize = 16 * 1024 * 1024;
const SCAN: usize = 512 * 1024;
pub(crate) const ERROR: &str = "写真一覧のデータが受け渡し上限を超えました。処理を中止しました。";

fn require(accepted: bool) -> Result<(), String> {
    accepted.then_some(()).ok_or_else(|| ERROR.into())
}

pub(crate) fn admit_envelope(_action: u32, bytes: usize) -> Result<(), String> {
    require(bytes <= ORDINARY)
}

fn admit_reply(ids: &BTreeSet<u32>, id: u32, bytes: usize) -> Result<(), String> {
    require(bytes <= if ids.contains(&id) { SCAN } else { ORDINARY })
}

pub(crate) fn admit_reply_input(ids: &BTreeSet<u32>, input: &str) -> Result<(), String> {
    if input.len() <= SCAN || ids.is_empty() {
        return Ok(());
    }
    let id = read_header(input, &[Field::Id])
        .map_err(|error| error.to_string())?
        .ok_or("missing field `id`")?;
    admit_reply(ids, id, input.len())
}

#[derive(Deserialize, PartialEq)]
#[serde(field_identifier, rename_all = "camelCase")]
enum Field {
    Id,
    #[serde(other)]
    Other,
}

fn read_header<'de, T: Deserialize<'de>>(
    input: &'de str,
    path: &[Field],
) -> Result<Option<T>, serde_json::Error> {
    let mut found = None;
    let result = Header {
        path,
        found: &mut found,
    }
    .deserialize(&mut serde_json::Deserializer::from_str(input));
    match found {
        Some(value) => Ok(Some(value)),
        None => result.map(|()| None),
    }
}

struct Header<'a, T> {
    path: &'a [Field],
    found: &'a mut Option<T>,
}

impl<'de, T: Deserialize<'de>> DeserializeSeed<'de> for Header<'_, T> {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<(), D::Error> {
        deserializer.deserialize_map(self)
    }
}

impl<'de, T: Deserialize<'de>> Visitor<'de> for Header<'_, T> {
    type Value = ();

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a JSON object")
    }

    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<(), M::Error> {
        let Some((field, rest)) = self.path.split_first() else {
            return Ok(());
        };
        while let Some(key) = map.next_key::<Field>()? {
            if &key != field {
                map.next_value::<IgnoredAny>()?;
            } else if rest.is_empty() {
                *self.found = Some(map.next_value()?);
                // An early Ok would make serde_json expect the closing brace.
                return Err(de::Error::custom("admission header read"));
            } else {
                map.next_value_seed(Header {
                    path: rest,
                    found: self.found,
                })?;
            }
        }
        Ok(())
    }
}

pub(crate) fn remember_replies(ids: &mut BTreeSet<u32>, value: &Value) {
    if let Some(effects) = value.as_array() {
        for effect in effects {
            if matches!(
                effect["effect"]["Io"]["type"].as_str(),
                Some("appleScanOpen" | "appleScanNext")
            ) && let Some(id) = effect["id"].as_u64().and_then(|id| u32::try_from(id).ok())
            {
                ids.insert(id);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn ordinary_requests_have_a_finite_envelope_budget() {
        let rejected = "写真一覧のデータが受け渡し上限を超えました。処理を中止しました。";
        assert_eq!(admit_envelope(15, ORDINARY), Ok(()));
        assert_eq!(admit_envelope(15, ORDINARY + 1), Err(rejected.into()));
    }
    #[test]
    fn both_page_types_have_a_smaller_budget_than_network_replies() {
        let mut ids = BTreeSet::new();
        remember_replies(
            &mut ids,
            &json!([
                {"id":1,"effect":{"Io":{"type":"appleScanOpen"}}},
                {"id":2,"effect":{"Io":{"type":"appleScanNext"}}},
                {"id":3,"effect":{"Io":{"type":"http"}}}
            ]),
        );
        for id in [1, 2] {
            assert!(admit_reply(&ids, id, SCAN).is_ok());
            assert!(admit_reply(&ids, id, SCAN + 1).is_err());
        }
        assert!(admit_reply(&ids, 3, ORDINARY).is_ok());
        assert!(admit_reply(&ids, 3, ORDINARY + 1).is_err());
        assert!(admit_envelope(1, ORDINARY + 1).is_err());
        ids.remove(&1);
        assert!(admit_reply(&ids, 1, ORDINARY).is_ok());
    }
}
