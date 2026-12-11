use crate::diagnostic::{self, Diagnostic, Problem};
use crate::model::{
    Action, Context, ContextId, EdgeKey, EntryRoute, Identify, Matcher, Profile, Spec, State,
    StateRef, Toolchain, Transition,
};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

pub const PLAN_VERSION: u32 = 1;

#[derive(Debug, Serialize)]
pub struct Plan {
    pub version: u32,
    pub contexts: Vec<ContextId>,
    pub profile: Profile,
    pub toolchain: Toolchain,
    pub probes: Vec<Matcher>,
    pub paths: Vec<PlannedPath>,
}

#[derive(Debug, Serialize)]
pub struct PlannedPath {
    pub id: String,
    pub entry: StateRef,
    pub launch: Vec<String>,
    pub arrive: Identify,
    pub steps: Vec<PlannedStep>,
}

#[derive(Debug, Serialize)]
pub struct PlannedStep {
    pub edge: EdgeKey,
    pub actions: Vec<Action>,
    pub arrive: Identify,
}

#[derive(Debug)]
pub struct ClassificationScope(BTreeSet<StateRef>);

impl ClassificationScope {
    #[must_use]
    pub fn for_path(spec: &Spec, profile: &Profile, path: &PlannedPath) -> Option<Self> {
        let entry = spec
            .contexts
            .get(&path.entry.context)?
            .entries
            .get(&path.entry.state)?;
        let EntryRoute::Launch(launch) = &entry.route else {
            return None;
        };
        let mut states = BTreeSet::new();
        let mut same_launch = Vec::new();
        let mut other_launch = Vec::new();
        for context in spec.contexts.values() {
            for (id, state) in &context.states {
                if !state.condition.admits(profile) {
                    continue;
                }
                let at = StateRef {
                    context: context.id.clone(),
                    state: id.clone(),
                };
                if let Some(entry) = context.entries.get(id)
                    && let EntryRoute::Launch(arguments) = &entry.route
                {
                    let entries = if arguments == launch {
                        &mut same_launch
                    } else {
                        &mut other_launch
                    };
                    entries.push(at.clone());
                }
                states.insert(at);
            }
        }
        let same = reachable_from(spec, profile, same_launch);
        let other = reachable_from(spec, profile, other_launch);
        states.retain(|state| same.contains(state) || !other.contains(state));
        Some(Self(states))
    }

    pub fn iter(&self) -> impl Iterator<Item = &StateRef> {
        self.0.iter()
    }
}

fn reachable_from(
    spec: &Spec,
    profile: &Profile,
    mut pending: Vec<StateRef>,
) -> BTreeSet<StateRef> {
    let mut states = BTreeSet::new();
    while let Some(state) = pending.pop() {
        if !states.insert(state.clone()) {
            continue;
        }
        if let Some(context) = spec.contexts.get(&state.context) {
            pending.extend(
                context
                    .transitions
                    .iter()
                    .filter(|t| t.key.from == state && keeps(spec, profile, t))
                    .map(|t| t.key.to.clone()),
            );
        }
    }
    states
}

pub fn render(plan: &Plan) -> serde_json::Result<Vec<u8>> {
    let mut bytes = serde_json::to_vec_pretty(plan)?;
    bytes.push(b'\n');
    Ok(bytes)
}

pub fn plan(
    spec: &Spec,
    contexts: &[&Context],
    profile: &Profile,
) -> Result<Plan, Vec<Diagnostic>> {
    let graph = Graph::new(spec, profile);
    let mut diagnostics = Vec::new();
    let mut routes = Vec::new();
    for context in contexts {
        routes.extend(graph.transition_routes(context, &mut diagnostics));
    }
    routes.sort_by(|a, b| a.steps.cmp(&b.steps));
    let maximal: Vec<Route> = routes
        .iter()
        .filter(|route| {
            !routes.iter().any(|other| {
                other.steps.len() > route.steps.len() && other.steps.starts_with(&route.steps)
            })
        })
        .cloned()
        .collect();
    diagnostics.extend(graph.language_mismatches(&maximal));
    if !diagnostics.is_empty() {
        return Err(diagnostic::sorted(diagnostics));
    }
    let paths = maximal
        .iter()
        .enumerate()
        .map(|(index, route)| graph.planned_path(index, route))
        .collect();
    Ok(Plan {
        version: PLAN_VERSION,
        contexts: contexts.iter().map(|context| context.id.clone()).collect(),
        profile: profile.clone(),
        toolchain: spec.toolchain.clone(),
        probes: graph.probes(),
        paths,
    })
}

#[derive(Clone, Debug)]
struct Route<'a> {
    start: StateRef,
    arrive: &'a Identify,
    launch: Vec<String>,
    steps: Vec<usize>,
}

struct Edge<'a> {
    transition: &'a Transition,
    arrive: &'a Identify,
}

struct Graph<'a> {
    spec: &'a Spec,
    profile: &'a Profile,
    edges: Vec<Edge<'a>>,
}

fn kept<'a>(spec: &'a Spec, profile: &Profile, state: &StateRef) -> Option<&'a State> {
    spec.state(state)
        .filter(|state| state.condition.admits(profile))
}

pub fn kept_transitions<'a>(
    spec: &'a Spec,
    context: &'a Context,
    profile: &'a Profile,
) -> impl Iterator<Item = &'a Transition> {
    context
        .transitions
        .iter()
        .filter(move |t| keeps(spec, profile, t))
}

fn keeps(spec: &Spec, profile: &Profile, transition: &Transition) -> bool {
    let key = &transition.key;
    transition.condition.admits(profile)
        && kept(spec, profile, &key.from).is_some()
        && kept(spec, profile, &key.to).is_some()
}

impl<'a> Graph<'a> {
    fn new(spec: &'a Spec, profile: &'a Profile) -> Self {
        let edges = spec
            .contexts
            .values()
            .flat_map(|context| &context.transitions)
            .filter(|t| keeps(spec, profile, t))
            .filter_map(|t| {
                Some(Edge {
                    transition: t,
                    arrive: &kept(spec, profile, &t.key.to)?.identify,
                })
            })
            .collect();
        Self {
            spec,
            profile,
            edges,
        }
    }

    fn key(&self, index: usize) -> &'a EdgeKey {
        &self.edges[index].transition.key
    }

    fn end(&self, route: &Route) -> StateRef {
        route
            .steps
            .last()
            .map_or_else(|| route.start.clone(), |&index| self.key(index).to.clone())
    }

    fn transition_routes(
        &self,
        context: &Context,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Vec<Route<'a>> {
        let known = diagnostics.len();
        let entries = self.entry_routes(context, &mut Vec::new(), diagnostics);
        let entries_failed = diagnostics.len() > known;
        let mut routes = Vec::new();
        for (index, edge) in self.edges.iter().enumerate() {
            let transition = edge.transition;
            if transition.key.from.context != context.id {
                continue;
            }
            match self.shortest(&context.id, &entries, &transition.key.from) {
                Some(mut route) => {
                    route.steps.push(index);
                    routes.push(route);
                }
                None if entries_failed => {}
                None => diagnostics.push(Diagnostic {
                    file: context.file.clone(),
                    position: transition.at,
                    problem: Problem::Unreachable {
                        profile: self.profile.id.clone(),
                        transition: transition.key.clone(),
                    },
                }),
            }
        }
        routes
    }

    fn entry_routes(
        &self,
        context: &Context,
        visiting: &mut Vec<ContextId>,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Vec<Route<'a>> {
        visiting.push(context.id.clone());
        let mut routes = Vec::new();
        for (state, entry) in &context.entries {
            let at = StateRef {
                context: context.id.clone(),
                state: state.clone(),
            };
            let Some(kept) = kept(self.spec, self.profile, &at) else {
                continue;
            };
            let problem = match &entry.route {
                EntryRoute::Launch(arguments) => {
                    let launch = arguments.clone();
                    routes.push(Route {
                        start: at,
                        arrive: &kept.identify,
                        launch,
                        steps: Vec::new(),
                    });
                    continue;
                }
                EntryRoute::Via(via) => match self.via_route(&at, via, visiting, diagnostics) {
                    Ok(route) => {
                        routes.push(route);
                        continue;
                    }
                    Err(problem) => *problem,
                },
            };
            diagnostics.push(Diagnostic {
                file: context.file.clone(),
                position: entry.at,
                problem,
            });
        }
        visiting.pop();
        routes
    }

    fn via_route(
        &self,
        entry: &StateRef,
        via: &StateRef,
        visiting: &mut Vec<ContextId>,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Result<Route<'a>, Box<Problem>> {
        let profile = self.profile.id.clone();
        let unreachable = || {
            Box::new(Problem::ViaUnreachable {
                profile: profile.clone(),
                entry: entry.clone(),
                via: via.clone(),
            })
        };
        if visiting.contains(&via.context) {
            return Err(Box::new(Problem::ViaCycle {
                entry: entry.clone(),
            }));
        }
        let other = self
            .spec
            .contexts
            .get(&via.context)
            .ok_or_else(unreachable)?;
        let routes = self.entry_routes(other, visiting, diagnostics);
        let mut route = self
            .shortest(&other.id, &routes, via)
            .ok_or_else(unreachable)?;
        let bridge = self
            .edges
            .iter()
            .position(|e| e.transition.key.from == *via && e.transition.key.to == *entry);
        let bridge = bridge.ok_or_else(|| {
            Box::new(Problem::NoBridge {
                profile,
                entry: entry.clone(),
                via: via.clone(),
            })
        })?;
        route.steps.push(bridge);
        Ok(route)
    }

    fn shortest(
        &self,
        context: &ContextId,
        routes: &[Route<'a>],
        target: &StateRef,
    ) -> Option<Route<'a>> {
        routes
            .iter()
            .filter_map(|route| self.extend(context, route, target))
            .min_by_key(|route| route.steps.len())
    }

    fn extend(
        &self,
        context: &ContextId,
        route: &Route<'a>,
        target: &StateRef,
    ) -> Option<Route<'a>> {
        let start = self.end(route);
        let mut reached_by: BTreeMap<StateRef, usize> = BTreeMap::new();
        let mut seen = BTreeSet::from([start.clone()]);
        let mut queue = VecDeque::from([start.clone()]);
        while !seen.contains(target) {
            let state = queue.pop_front()?;
            for (index, edge) in self.edges.iter().enumerate() {
                let key = &edge.transition.key;
                if key.from == state && key.to.context == *context && seen.insert(key.to.clone()) {
                    reached_by.insert(key.to.clone(), index);
                    queue.push_back(key.to.clone());
                }
            }
        }
        let mut steps = Vec::new();
        let mut state = target.clone();
        while let Some(&index) = reached_by.get(&state) {
            steps.push(index);
            state = self.key(index).from.clone();
        }
        steps.reverse();
        let mut extended = route.clone();
        extended.steps.extend(steps);
        Some(extended)
    }

    fn language_mismatches(&self, routes: &[Route]) -> Vec<Diagnostic> {
        let touched: BTreeSet<&ContextId> = routes
            .iter()
            .flat_map(|route| {
                let steps = route.steps.iter().flat_map(|&index| {
                    let key = self.key(index);
                    [&key.from.context, &key.to.context]
                });
                std::iter::once(&route.start.context).chain(steps)
            })
            .collect();
        touched
            .into_iter()
            .filter_map(|id| self.spec.contexts.get(id))
            .filter_map(|context| {
                let language = context.language.as_ref()?;
                (*language != self.profile.app_language).then(|| Diagnostic {
                    file: context.file.clone(),
                    position: None,
                    problem: Problem::LanguageMismatch {
                        language: language.clone(),
                        profile: self.profile.id.clone(),
                        app_language: self.profile.app_language.clone(),
                    },
                })
            })
            .collect()
    }

    fn probes(&self) -> Vec<Matcher> {
        let probes: BTreeSet<&Matcher> = self
            .spec
            .contexts
            .values()
            .flat_map(|context| context.states.values())
            .filter(|state| state.condition.admits(self.profile))
            .flat_map(|state| state.identify.matchers().chain(&state.expect))
            .filter(|matcher| matcher.hittable().is_some())
            .collect();
        probes.into_iter().cloned().collect()
    }

    fn planned_path(&self, index: usize, route: &Route) -> PlannedPath {
        let launch = route
            .launch
            .iter()
            .chain(&self.profile.launch)
            .cloned()
            .collect();
        let steps = route
            .steps
            .iter()
            .map(|&index| {
                let edge = &self.edges[index];
                PlannedStep {
                    edge: edge.transition.key.clone(),
                    actions: edge.transition.actions.clone(),
                    arrive: edge.arrive.clone(),
                }
            })
            .collect();
        PlannedPath {
            id: format!("p{:02}", index + 1),
            entry: route.start.clone(),
            launch,
            arrive: route.arrive.clone(),
            steps,
        }
    }
}
