use crate::model::{Context, Identify, Matcher, Profile, Role, Spec, StateRef};
use crate::trace::{Element, Tree};
use serde::Serialize;
use std::collections::BTreeSet;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
pub struct Fingerprint(BTreeSet<(Role, String)>);

impl Fingerprint {
    #[must_use]
    pub fn of(tree: &Tree) -> Self {
        let mut pairs = BTreeSet::new();
        collect_ids(&tree.root, &mut pairs);
        Self(pairs)
    }

    pub fn pairs(&self) -> impl Iterator<Item = (Role, &str)> {
        self.0.iter().map(|(role, id)| (*role, id.as_str()))
    }
}

fn collect_ids(element: &Element, pairs: &mut BTreeSet<(Role, String)>) {
    if let Some(id) = &element.id {
        pairs.insert((element.role, id.clone()));
    }
    for child in &element.children {
        collect_ids(child, pairs);
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Classification {
    Known { state: StateRef },
    Unknown { fingerprint: Fingerprint },
    Ambiguous { states: Vec<StateRef> },
}

#[derive(Debug)]
pub struct ClassificationScope(BTreeSet<StateRef>);

impl ClassificationScope {
    #[must_use]
    pub fn for_launch(spec: &Spec, profile: &Profile, launch: &[String]) -> Self {
        let entry_launch = launch.strip_suffix(profile.launch.as_slice());
        let contexts = spec.contexts.values().filter(|context| {
            !context.isolated
                || entry_launch
                    .is_some_and(|arguments| spec.launch_sets[&context.id].contains(arguments))
        });
        Self::from_contexts(contexts, profile)
    }

    fn from_contexts<'a>(contexts: impl Iterator<Item = &'a Context>, profile: &Profile) -> Self {
        let mut states = BTreeSet::new();
        for context in contexts {
            for (id, state) in &context.states {
                if state.condition.admits(profile) {
                    states.insert(StateRef {
                        context: context.id.clone(),
                        state: id.clone(),
                    });
                }
            }
        }
        Self(states)
    }
}

#[derive(Debug)]
pub(crate) struct PathClassificationScopes {
    profile_wide: ClassificationScope,
    launch_matched: ClassificationScope,
}

impl PathClassificationScopes {
    pub(crate) fn new(spec: &Spec, profile: &Profile, launch: &[String]) -> Self {
        Self {
            profile_wide: ClassificationScope::from_contexts(spec.contexts.values(), profile),
            launch_matched: ClassificationScope::for_launch(spec, profile, launch),
        }
    }

    pub(crate) fn for_arrival(&self, spec: &Spec, expected: &StateRef) -> &ClassificationScope {
        if spec.contexts[&expected.context].isolated {
            &self.launch_matched
        } else {
            &self.profile_wide
        }
    }
}

#[must_use]
pub fn classify(spec: &Spec, scope: &ClassificationScope, tree: &Tree) -> Classification {
    let mut states: Vec<StateRef> = scope
        .0
        .iter()
        .filter(|at| {
            spec.state(at)
                .is_some_and(|state| holds(&state.identify, tree))
        })
        .cloned()
        .collect();
    match (states.pop(), states.is_empty()) {
        (None, _) => Classification::Unknown {
            fingerprint: Fingerprint::of(tree),
        },
        (Some(state), true) => Classification::Known { state },
        (Some(last), false) => {
            states.push(last);
            Classification::Ambiguous { states }
        }
    }
}

#[must_use]
pub fn holds(identify: &Identify, tree: &Tree) -> bool {
    let present = |matcher: &Matcher| matches(matcher, tree);
    identify.all().iter().all(present)
        && (identify.any().is_empty() || identify.any().iter().any(present))
        && !identify.none().iter().any(present)
}

#[must_use]
pub fn matches(matcher: &Matcher, tree: &Tree) -> bool {
    match matcher.hittable() {
        None => contains(&tree.root, matcher),
        Some(wanted) => tree
            .probes
            .iter()
            .find(|probe| probe.matcher == *matcher)
            .is_some_and(|probe| {
                if wanted {
                    probe.hittable > 0
                } else {
                    probe.matched > probe.hittable
                }
            }),
    }
}

pub(crate) fn contains(element: &Element, matcher: &Matcher) -> bool {
    describes(matcher, element)
        || element
            .children
            .iter()
            .any(|child| contains(child, matcher))
}

fn describes(matcher: &Matcher, element: &Element) -> bool {
    matcher
        .id()
        .is_none_or(|id| element.id.as_deref().is_some_and(|text| id.matches(text)))
        && matcher.role().is_none_or(|role| element.role == role)
        && matcher
            .label()
            .is_none_or(|label| label.matches(&element.label))
        && matcher.value().is_none_or(|value| {
            element
                .value
                .as_deref()
                .is_some_and(|text| value.matches(text))
        })
        && matcher
            .enabled()
            .is_none_or(|enabled| element.enabled == enabled)
        && matcher
            .selected()
            .is_none_or(|selected| element.selected == selected)
}
