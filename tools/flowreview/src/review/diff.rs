use crate::model::Role;
use crate::trace::{Element, Rect, Tree};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Change {
    pub element: String,
    pub field: &'static str,
    pub before: Option<String>,
    pub after: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Key<'a> {
    Id(&'a str),
    Anonymous(Option<Box<Self>>, Role, &'a str, usize),
}

impl fmt::Display for Key<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Id(id) => f.write_str(id),
            Self::Anonymous(parent, role, label, index) => {
                if let Some(parent) = parent {
                    write!(f, "{parent}/")?;
                }
                write!(f, "{role} {label:?} [{}]", index + 1)
            }
        }
    }
}

type Elements<'a> = BTreeMap<Key<'a>, Vec<&'a Element>>;

fn index<'a>(siblings: &'a [Element], parent: Option<&Key<'a>>, result: &mut Elements<'a>) {
    let mut positions = BTreeMap::new();
    for element in siblings {
        let key = if let Some(id) = element.id.as_deref().filter(|id| !id.is_empty()) {
            Key::Id(id)
        } else {
            let position = positions.entry((element.role, &element.label)).or_default();
            let key = Key::Anonymous(
                parent.cloned().map(Box::new),
                element.role,
                &element.label,
                *position,
            );
            *position += 1;
            key
        };
        result.entry(key.clone()).or_default().push(element);
        index(&element.children, Some(&key), result);
    }
}

fn frame(rect: Rect) -> String {
    format!("({}, {}) {} × {}", rect.x, rect.y, rect.width, rect.height)
}

fn describe(element: &Element) -> String {
    format!("{} {:?}", element.role, element.label)
}

#[must_use]
pub fn tree_diff(base: &Tree, head: &Tree) -> Vec<Change> {
    let (mut left, mut right) = (Elements::new(), Elements::new());
    index(std::slice::from_ref(&base.root), None, &mut left);
    index(std::slice::from_ref(&head.root), None, &mut right);
    let mut changes = Vec::new();
    for key in left.keys().chain(right.keys()).collect::<BTreeSet<_>>() {
        let old = left.get(key).map_or(&[][..], Vec::as_slice);
        let new = right.get(key).map_or(&[][..], Vec::as_slice);
        for i in 0..old.len().max(new.len()) {
            let mut add = |field, before, after| {
                changes.push(Change {
                    element: key.to_string(),
                    field,
                    before,
                    after,
                });
            };
            match (old.get(i), new.get(i)) {
                (Some(a), Some(b)) => {
                    if a.label != b.label {
                        add("label", Some(a.label.clone()), Some(b.label.clone()));
                    }
                    if a.value != b.value {
                        add("value", a.value.clone(), b.value.clone());
                    }
                    if a.enabled != b.enabled {
                        add(
                            "enabled",
                            Some(a.enabled.to_string()),
                            Some(b.enabled.to_string()),
                        );
                    }
                    if a.frame != b.frame {
                        add("frame", Some(frame(a.frame)), Some(frame(b.frame)));
                    }
                }
                (Some(a), None) => add("removed", Some(describe(a)), None),
                (None, Some(b)) => add("added", None, Some(describe(b))),
                (None, None) => (),
            }
        }
    }
    changes
}
