//! Native catalog snapshots can exceed a network page. Only core-issued bulk
//! replies and local catalog persistence receive the larger, still finite budget.
use serde::{
    Deserialize, Deserializer,
    de::{self, DeserializeSeed, IgnoredAny, MapAccess, Visitor},
};
use serde_json::{Value, value::RawValue};
use std::{collections::BTreeSet, fmt};

pub const QUERY_RESPONSE: usize = 256 * 1024;
pub fn query_bytes(kind: u32) -> usize {
    match kind {
        1 | 2 => 16 * 1024,
        3 | 6 | 8 | 9 | 13..=15 | 17 | 19..=26 => 32 * 1024,
        4 => 12 * 1024,
        5 | 10 => 128 * 1024,
        7 | 11 | 12 | 16 | 18 => 256,
        _ => 0,
    }
}

const ORDINARY: usize = 16 * 1024 * 1024;
const CATALOG: usize = 256 * 1024 * 1024;
pub(crate) const ERROR: &str = "写真一覧のデータが受け渡し上限を超えました。処理を中止しました。";

fn require(accepted: bool) -> Result<(), String> {
    accepted.then_some(()).ok_or_else(|| ERROR.into())
}

pub(crate) fn admit_envelope(action: u32, bytes: usize) -> Result<(), String> {
    require(
        bytes
            <= if matches!(action, 1 | 15) {
                CATALOG
            } else {
                ORDINARY
            },
    )
}

fn admit_catalog(kind: Option<&str>, bytes: usize) -> Result<(), String> {
    require(
        bytes <= CATALOG
            && (bytes <= ORDINARY || matches!(kind, Some("persist" | "persistIfCurrent"))),
    )
}

fn admit_reply(ids: &BTreeSet<u32>, id: u32, bytes: usize) -> Result<(), String> {
    require(bytes <= CATALOG && (bytes <= ORDINARY || ids.contains(&id)))
}

pub(crate) fn admit_catalog_input(input: &str) -> Result<(), String> {
    if input.len() <= ORDINARY {
        return Ok(());
    }
    let kind = match read_header::<&RawValue>(input, &[Field::Command, Field::Type]) {
        Ok(raw) => raw.and_then(|raw| serde_json::from_str::<String>(raw.get()).ok()),
        Err(error) if error.is_data() => None,
        Err(error) => return Err(error.to_string()),
    };
    admit_catalog(kind.as_deref(), input.len())
}

pub(crate) fn admit_reply_input(ids: &BTreeSet<u32>, input: &str) -> Result<(), String> {
    if input.len() <= ORDINARY {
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
    Command,
    Type,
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
                Some("appleScan" | "readState" | "readStateVersioned")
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
    fn catalog_admission_keeps_ordinary_and_bulk_rejection_boundaries() {
        let rejected = "写真一覧のデータが受け渡し上限を超えました。処理を中止しました。";
        let mut input = r#"{"root":"test","command":{"type":"read"}}"#.to_owned();
        input.extend(std::iter::repeat_n(' ', ORDINARY - input.len()));
        assert_eq!(admit_catalog_input(&input), Ok(()));
        input.push(' ');
        assert_eq!(admit_catalog_input(&input), Err(rejected.into()));
        for kind in ["persist", "persistIfCurrent", "readVersioned", "unknown"] {
            let mut input =
                format!(r#"{{"root":"test","command":{{"extra":null,"type":"{kind}"}}}}"#);
            input.extend(std::iter::repeat_n(' ', ORDINARY + 1 - input.len()));
            let expected = if matches!(kind, "persist" | "persistIfCurrent") {
                Ok(())
            } else {
                Err(rejected.into())
            };
            assert_eq!(admit_catalog_input(&input), expected);
        }
        assert_eq!(admit_envelope(15, CATALOG), Ok(()));
        assert_eq!(admit_envelope(15, CATALOG + 1), Err(rejected.into()));
        assert_eq!(admit_catalog(Some("persist"), CATALOG), Ok(()));
        assert_eq!(
            admit_catalog(Some("persist"), CATALOG + 1),
            Err(rejected.into())
        );
    }

    #[test]
    fn budgets_remain_bounded_and_network_replies_cannot_claim_bulk_authority() {
        let mut ids = BTreeSet::new();
        remember_replies(
            &mut ids,
            &json!([
                {"id":1,"effect":{"Io":{"type":"appleScan"}}},
                {"id":2,"effect":{"Io":{"type":"readState"}}},
                {"id":3,"effect":{"Io":{"type":"http"}}}
            ]),
        );
        assert!(admit_reply(&ids, 1, CATALOG).is_ok());
        assert!(admit_reply(&ids, 2, CATALOG).is_ok());
        assert!(admit_reply(&ids, 3, ORDINARY + 1).is_err());
        assert!(admit_reply(&ids, 4, ORDINARY + 1).is_err());
        assert!(admit_envelope(0, ORDINARY + 1).is_err());
        assert!(admit_envelope(1, CATALOG).is_ok());
        assert!(admit_envelope(1, CATALOG + 1).is_err());
        assert!(admit_envelope(15, CATALOG + 1).is_err());
        assert!(admit_catalog(Some("persist"), ORDINARY + 1).is_ok());
        assert!(admit_catalog(Some("search"), ORDINARY + 1).is_err());
    }
    #[test]
    fn versioned_local_io_keeps_finite_bulk_budget_without_network_authority() {
        let mut ids = BTreeSet::new();
        remember_replies(
            &mut ids,
            &json!([
                {"id":41,"effect":{"Io":{"type":"readStateVersioned"}}},
                {"id":42,"effect":{"Io":{"type":"http"}}}
            ]),
        );
        assert!(admit_reply(&ids, 41, CATALOG).is_ok());
        assert!(admit_reply(&ids, 41, CATALOG + 1).is_err());
        assert!(admit_reply(&ids, 42, ORDINARY + 1).is_err());
        assert!(admit_reply(&ids, 99, ORDINARY + 1).is_err());
        ids.remove(&41);
        assert!(admit_reply(&ids, 41, ORDINARY + 1).is_err());
        assert!(admit_catalog(Some("persistIfCurrent"), ORDINARY + 1).is_ok());
        assert!(admit_envelope(15, CATALOG + 1).is_err());
        assert!(admit_catalog(Some("persistIfCurrent"), CATALOG + 1).is_err());
        assert!(admit_catalog(Some("readVersioned"), ORDINARY + 1).is_err());
    }
}
