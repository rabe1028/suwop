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

fn count_ids<'a>(element: &'a Element, counts: &mut BTreeMap<&'a str, usize>) {
    if let Some(id) = element.id.as_deref().filter(|id| !id.is_empty()) {
        *counts.entry(id).or_default() += 1;
    }
    for child in &element.children {
        count_ids(child, counts);
    }
}

fn ids_unique_in_both<'a>(base: &'a Tree, head: &'a Tree) -> BTreeSet<&'a str> {
    let (mut left, mut right) = (BTreeMap::new(), BTreeMap::new());
    count_ids(&base.root, &mut left);
    count_ids(&head.root, &mut right);
    left.into_iter()
        .filter(|&(id, count)| count == 1 && right.get(id) == Some(&1))
        .map(|(id, _)| id)
        .collect()
}

fn on_screen_order(a: &Element, b: &Element) -> std::cmp::Ordering {
    let (a, b) = (a.frame, b.frame);
    a.y.total_cmp(&b.y)
        .then(a.x.total_cmp(&b.x))
        .then(a.height.total_cmp(&b.height))
        .then(a.width.total_cmp(&b.width))
}

fn index<'a>(
    siblings: &'a [Element],
    parent: Option<&Key<'a>>,
    ids: &BTreeSet<&str>,
    result: &mut Elements<'a>,
) {
    let mut positions = BTreeMap::new();
    let mut ordered: Vec<_> = siblings.iter().collect();
    // Not tree order: XCUITest lists overlapping siblings in either order on two launches of one build.
    ordered.sort_by(|a, b| on_screen_order(a, b));
    for element in ordered {
        let key = if let Some(id) = element.id.as_deref().filter(|id| ids.contains(id)) {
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
        index(&element.children, Some(&key), ids, result);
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
    let ids = ids_unique_in_both(base, head);
    let (mut left, mut right) = (Elements::new(), Elements::new());
    index(std::slice::from_ref(&base.root), None, &ids, &mut left);
    index(std::slice::from_ref(&head.root), None, &ids, &mut right);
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
                    if a.role != b.role {
                        add("role", Some(a.role.to_string()), Some(b.role.to_string()));
                    }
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
                    if a.selected != b.selected {
                        add(
                            "selected",
                            Some(a.selected.to_string()),
                            Some(b.selected.to_string()),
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
