use super::{Change, Difference};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

pub struct Screen<'a> {
    pub key: String,
    pub difference: &'a Difference,
    pub visible: bool,
}

type Identity<'a> = (&'a str, &'a str, Option<&'a str>, Option<&'a str>);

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

pub fn repeats(screens: &[Screen<'_>]) -> BTreeMap<String, String> {
    let mut candidates: Vec<_> = screens
        .iter()
        .filter(|screen| screen.difference.paired)
        .map(|screen| {
            let changes: BTreeSet<_> = screen
                .difference
                .changes
                .iter()
                .filter_map(identity)
                .collect();
            (screen, changes)
        })
        .filter(|(_, changes)| !changes.is_empty())
        .collect();
    candidates.sort_by_key(|(_, changes)| Reverse(changes.len()));
    let mut leads: Vec<(&Screen<'_>, BTreeSet<Identity<'_>>)> = Vec::new();
    let mut repeats = BTreeMap::new();
    for (screen, changes) in candidates {
        let lead = leads
            .iter()
            .find(|(lead, shown)| lead.visible == screen.visible && changes.is_subset(shown));
        if let Some((lead, _)) = lead {
            repeats.insert(screen.key.clone(), lead.key.clone());
        } else {
            leads.push((screen, changes));
        }
    }
    repeats
}
