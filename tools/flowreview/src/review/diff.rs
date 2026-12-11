use crate::model::Role;
use crate::sha256::hex_digest;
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

fn ids_in_both<'a>(
    base: &'a Tree,
    head: &'a Tree,
    keep: impl Fn(usize, usize) -> bool,
) -> BTreeSet<&'a str> {
    let (mut left, mut right) = (BTreeMap::new(), BTreeMap::new());
    count_ids(&base.root, &mut left);
    count_ids(&head.root, &mut right);
    left.into_iter()
        .filter(|&(id, count)| right.get(id).is_some_and(|&other| keep(count, other)))
        .map(|(id, _)| id)
        .collect()
}

fn unordered_shape(element: &Element, ids: &BTreeSet<&str>) -> String {
    let mut children: Vec<_> = element
        .children
        .iter()
        .map(|child| unordered_shape(child, ids))
        .collect();
    children.sort_unstable();
    let Rect {
        x,
        y,
        width,
        height,
    } = element.frame;
    // Not the bare coordinates: -0.0 and 0.0 are one frame to the field comparison below.
    let fields = format!(
        "{:?}\u{1f}{}\u{1f}{:?}\u{1f}{:?}\u{1f}{}\u{1f}{}\u{1f}{} {} {} {}\u{1f}{}",
        element.id.as_deref().filter(|id| ids.contains(id)),
        element.role,
        element.label,
        element.value,
        element.enabled,
        element.selected,
        x + 0.0,
        y + 0.0,
        width + 0.0,
        height + 0.0,
        children.join(",")
    );
    hex_digest(fields.as_bytes())
}

fn index<'a>(
    siblings: &'a [Element],
    parent: Option<&Key<'a>>,
    ids: &BTreeSet<&str>,
    result: &mut Elements<'a>,
) {
    let mut positions = BTreeMap::new();
    for element in siblings {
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
    // Not a screen-order key for unnamed siblings: a resize that flips that order pairs the wrong elements.
    let shared = ids_in_both(base, head, |_, _| true);
    if unordered_shape(&base.root, &shared) == unordered_shape(&head.root, &shared) {
        return Vec::new();
    }
    let ids = ids_in_both(base, head, |left, right| left == 1 && right == 1);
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
    changes.sort_by_key(|change| change.field == "frame");
    changes
}
