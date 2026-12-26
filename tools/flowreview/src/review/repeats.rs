use super::{Change, Difference};
use std::cmp::Reverse;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pixels {
    Match,
    Outlined { regions: usize },
    Incomparable,
}

pub struct Screen<'a> {
    pub key: String,
    pub difference: &'a Difference,
    pub pixels: Pixels,
}

type Identity<'a> = (&'a str, &'a str, Option<&'a str>, Option<&'a str>);
type Counts<'a> = BTreeMap<Identity<'a>, usize>;

fn identity(change: &Change) -> Option<Identity<'_>> {
    let (before, after) = (change.before.as_deref(), change.after.as_deref());
    let unnamed = |text: Option<&str>| text.is_some_and(|text| text.ends_with(" \"\""));
    let element = match change.field {
        "frame" => return None,
        "label" => "",
        "added" | "removed" if !unnamed(before) && !unnamed(after) => "",
        _ => change.element.as_str(),
    };
    Some((element, change.field, before, after))
}

impl Pixels {
    fn covers(self, other: Self) -> bool {
        match (self, other) {
            (Self::Match, Self::Match) => true,
            (Self::Outlined { regions }, Self::Outlined { regions: others }) => regions >= others,
            _ => false,
        }
    }
}

fn counts(difference: &Difference) -> Counts<'_> {
    let mut counts = Counts::new();
    for identity in difference.changes.iter().filter_map(identity) {
        *counts.entry(identity).or_default() += 1;
    }
    counts
}

fn shows_all(lead: &Counts<'_>, changes: &Counts<'_>) -> bool {
    changes
        .iter()
        .all(|(identity, count)| lead.get(identity).is_some_and(|shown| shown >= count))
}

pub fn repeats(screens: &[Screen<'_>]) -> BTreeMap<String, String> {
    let mut candidates: Vec<_> = screens
        .iter()
        .filter(|screen| screen.difference.paired)
        .map(|screen| (screen, counts(screen.difference)))
        .filter(|(_, changes)| !changes.is_empty())
        .collect();
    candidates.sort_by_key(|(_, changes)| Reverse(changes.values().sum::<usize>()));
    let mut leads: Vec<(&Screen<'_>, Counts<'_>)> = Vec::new();
    let mut repeats = BTreeMap::new();
    for (screen, changes) in candidates {
        let lead = leads
            .iter()
            .filter(|_| screen.difference.one_sided == 0)
            .find(|(lead, shown)| lead.pixels.covers(screen.pixels) && shows_all(shown, &changes));
        if let Some((lead, _)) = lead {
            repeats.insert(screen.key.clone(), lead.key.clone());
        } else {
            leads.push((screen, changes));
        }
    }
    repeats
}
