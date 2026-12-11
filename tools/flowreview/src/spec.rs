use crate::diagnostic::{self, ActionProblem, Diagnostic, Problem};
use crate::model::{
    Action, Appearance, Condition, Context, ContextId, Direction, EdgeKey, Entry, EntryRoute,
    Identify, LaunchSets, Matcher, MatcherFields, PixelRect, Platform, Position, Profile,
    ProfileId, Spec, State, StateId, StateRef, StringMatcher, TextSize, Toolchain, Trait, TraitKey,
    Transition,
};
use serde::Deserialize;
use serde::de::{self, DeserializeOwned, MapAccess, Visitor};
use serde_saphyr::{DefaultMessageFormatter, Location, MessageFormatter, Spanned};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::marker::PhantomData;
use std::path::{Path, PathBuf};

pub const PROFILES_FILE: &str = "profiles.yaml";

pub fn load(dir: &Path) -> Result<Spec, Vec<Diagnostic>> {
    let mut report = Report::default();
    let profiles_file = dir.join(PROFILES_FILE);
    let raw_profiles = report.yaml::<RawProfiles>(&profiles_file);
    let traits = raw_profiles.as_ref().map(|raw| {
        raw.profiles
            .value
            .0
            .iter()
            .flat_map(|(_, profile)| profile.traits())
            .collect::<BTreeSet<_>>()
    });
    let (profiles, toolchain) = match raw_profiles {
        Some(raw) => (
            report.profiles(&profiles_file, raw.profiles),
            report.toolchain(dir, &profiles_file, &raw.toolchain),
        ),
        None => (BTreeMap::new(), None),
    };

    let mut parsed = Vec::new();
    let mut unparsed = false;
    for file in report.context_files(dir) {
        match report.yaml::<RawContext>(&file) {
            Some(raw) => parsed.push((file, raw)),
            None => unparsed = true,
        }
    }

    let catalog = report.catalog(&parsed);
    let mut contexts = BTreeMap::new();
    for (file, raw) in &parsed {
        let Some((id, owner)) = catalog.owner_of(raw) else {
            continue;
        };
        if owner != file {
            continue;
        }
        let reader = FileReader {
            file,
            context: id.clone(),
            catalog: &catalog,
            known_traits: traits.as_ref(),
            lenient_contexts: unparsed,
            diagnostics: &mut report.0,
            labels: Vec::new(),
        };
        contexts.insert(id, reader.context(raw));
    }
    let launch_sets = launch_sets(&contexts);
    report.isolation(&contexts, &launch_sets);

    match toolchain {
        Some(toolchain) if report.0.is_empty() => Ok(Spec {
            contexts,
            profiles,
            toolchain,
            launch_sets,
        }),
        _ => Err(diagnostic::sorted(report.0)),
    }
}

fn launch_sets(contexts: &BTreeMap<ContextId, Context>) -> LaunchSets {
    let mut sets = LaunchSets::new();
    loop {
        let next = contexts
            .iter()
            .map(|(id, context)| {
                let mut launches = BTreeSet::new();
                for entry in context.entries.values() {
                    match &entry.route {
                        EntryRoute::Launch(arguments) => {
                            launches.insert(arguments.clone());
                        }
                        EntryRoute::Via(via) => {
                            if let Some(inherited) = sets.get(&via.context) {
                                launches.extend(inherited.iter().cloned());
                            }
                        }
                    }
                }
                (id.clone(), launches)
            })
            .collect();
        if next == sets {
            return sets;
        }
        sets = next;
    }
}

#[derive(Default)]
struct Report(Vec<Diagnostic>);

impl Report {
    fn isolation(&mut self, contexts: &BTreeMap<ContextId, Context>, launch_sets: &LaunchSets) {
        for context in contexts.values() {
            for transition in &context.transitions {
                let target = &transition.key.to.context;
                if *target != context.id
                    && contexts.get(target).is_some_and(|to| to.isolated)
                    && let Some(missing_launch) = launch_sets[&context.id]
                        .difference(&launch_sets[target])
                        .next()
                {
                    self.push(
                        &context.file,
                        transition.at,
                        Problem::TransitionIntoIsolatedContext {
                            edge: transition.key.clone(),
                            missing_launch: missing_launch.clone(),
                        },
                    );
                }
            }
        }
    }

    fn push(&mut self, file: &Path, position: Option<Position>, problem: Problem) {
        self.0.push(Diagnostic {
            file: file.to_owned(),
            position,
            problem,
        });
    }

    fn yaml<T: DeserializeOwned>(&mut self, file: &Path) -> Option<T> {
        let text = self.read(file)?;
        serde_saphyr::from_str(&text)
            .map_err(|error| {
                let message = DefaultMessageFormatter.format_message(error.without_snippet());
                self.push(
                    file,
                    error.location().and_then(position),
                    Problem::Yaml(printable(&message)),
                );
            })
            .ok()
    }

    fn read(&mut self, file: &Path) -> Option<String> {
        fs::read_to_string(file)
            .map_err(|error| self.push(file, None, Problem::Read(error.to_string())))
            .ok()
    }

    fn context_files(&mut self, dir: &Path) -> Vec<PathBuf> {
        let entries = match fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(error) => {
                self.push(dir, None, Problem::Read(error.to_string()));
                return Vec::new();
            }
        };
        let mut files: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| {
                path.extension()
                    .is_some_and(|extension| extension == "yaml")
                    && path.file_name().is_some_and(|name| name != PROFILES_FILE)
            })
            .collect();
        files.sort();
        files
    }

    fn profiles(
        &mut self,
        file: &Path,
        raw: Spanned<Pairs<Spanned<String>, RawProfile>>,
    ) -> BTreeMap<ProfileId, Profile> {
        if raw.value.0.is_empty() {
            self.push(file, position(raw.referenced), Problem::NoProfiles);
        }
        let mut profiles = BTreeMap::new();
        for (key, profile) in raw.value.0 {
            match ProfileId::parse(&key.value) {
                Ok(id) => {
                    profiles.insert(id.clone(), profile.into_profile(id));
                }
                Err(error) => self.push(file, position(key.referenced), error.into()),
            }
        }
        profiles
    }

    fn toolchain(
        &mut self,
        dir: &Path,
        profiles_file: &Path,
        path: &Spanned<String>,
    ) -> Option<Toolchain> {
        let file = dir.join(&path.value);
        if !file.is_file() {
            self.push(
                profiles_file,
                position(path.referenced),
                Problem::MissingToolchain(file),
            );
            return None;
        }
        let text = self.read(&file)?;
        serde_json::from_str(&text)
            .map_err(|error| {
                let at = Position {
                    line: u64::try_from(error.line()).unwrap_or_default(),
                    column: u64::try_from(error.column()).unwrap_or_default(),
                };
                let suffix = format!(" at line {} column {}", at.line, at.column);
                let message = error.to_string();
                let message = message.strip_suffix(&suffix).unwrap_or(&message).to_owned();
                self.push(&file, (at.line > 0).then_some(at), Problem::Json(message));
            })
            .ok()
    }

    fn catalog(&mut self, parsed: &[(PathBuf, RawContext)]) -> Catalog {
        let mut catalog = Catalog::default();
        for (file, raw) in parsed {
            let id = match ContextId::parse(&raw.context.value) {
                Ok(id) => id,
                Err(error) => {
                    self.push(file, position(raw.context.referenced), error.into());
                    continue;
                }
            };
            if let Some((first, _)) = catalog.contexts.get(&id) {
                let problem = Problem::DuplicateContext {
                    context: id,
                    first: first.clone(),
                };
                self.push(file, position(raw.context.referenced), problem);
                continue;
            }
            let states = raw
                .states
                .0
                .iter()
                .filter_map(|(key, _)| StateId::parse(&key.value).ok())
                .collect();
            catalog.contexts.insert(id, (file.clone(), states));
        }
        catalog
    }
}

#[derive(Default)]
struct Catalog {
    contexts: BTreeMap<ContextId, (PathBuf, BTreeSet<StateId>)>,
}

impl Catalog {
    fn owner_of(&self, raw: &RawContext) -> Option<(ContextId, &PathBuf)> {
        let id = ContextId::parse(&raw.context.value).ok()?;
        let (file, _) = self.contexts.get(&id)?;
        Some((id, file))
    }
}

fn position(location: Location) -> Option<Position> {
    (location.line() > 0).then(|| Position {
        line: location.line(),
        column: location.column(),
    })
}

fn printable(message: &str) -> String {
    message
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

struct FileReader<'a> {
    file: &'a Path,
    context: ContextId,
    catalog: &'a Catalog,
    known_traits: Option<&'a BTreeSet<(TraitKey, String)>>,
    lenient_contexts: bool,
    diagnostics: &'a mut Vec<Diagnostic>,
    labels: Vec<Location>,
}

impl FileReader<'_> {
    fn report(&mut self, at: Location, problem: impl Into<Problem>) {
        self.diagnostics.push(Diagnostic {
            file: self.file.to_owned(),
            position: position(at),
            problem: problem.into(),
        });
    }

    fn context(mut self, raw: &RawContext) -> Context {
        if raw.entries.value.0.is_empty() {
            self.report(raw.entries.referenced, Problem::NoEntries);
        }
        let mut entries = BTreeMap::new();
        for (key, entry) in &raw.entries.value.0 {
            let state = self.own_state(key);
            if let (Some(state), Some(entry)) = (state, self.entry(entry)) {
                entries.insert(state, entry);
            }
        }
        let mut states = BTreeMap::new();
        for (key, state) in &raw.states.0 {
            let id = StateId::parse(&key.value).map_err(|error| self.report(key.referenced, error));
            if let (Ok(id), Some(state)) = (id, self.state(state)) {
                states.insert(id, state);
            }
        }
        let mut keys = BTreeSet::new();
        let mut transitions = Vec::new();
        for raw in &raw.transitions {
            let Some(transition) = self.transition(raw) else {
                continue;
            };
            if !keys.insert(transition.key.clone()) {
                self.report(
                    raw.referenced,
                    Problem::DuplicateTransition(transition.key.clone()),
                );
            }
            transitions.push(transition);
        }
        if raw.language.is_none()
            && let Some(first) = self.labels.first().copied()
        {
            self.report(first, Problem::LabelWithoutLanguage);
        }
        Context {
            id: self.context,
            file: self.file.to_owned(),
            title: raw.title.clone(),
            language: raw.language.clone(),
            isolated: raw.isolated,
            entries,
            states,
            transitions,
        }
    }

    fn entry(&mut self, raw: &Spanned<RawEntry>) -> Option<Entry> {
        let route = match (&raw.value.launch, &raw.value.via) {
            (Some(arguments), None) => EntryRoute::Launch(arguments.clone()),
            (None, Some(via)) => EntryRoute::Via(self.reference(via)?),
            _ => {
                self.report(raw.referenced, Problem::EntryShape);
                return None;
            }
        };
        Some(Entry {
            route,
            at: position(raw.referenced),
        })
    }

    fn state(&mut self, raw: &RawState) -> Option<State> {
        let identify = self.identify(&raw.identify);
        let expect = self.matchers(&raw.expect);
        let forbid = self.tree_matchers(&raw.forbid, "forbid");
        let condition = self.condition(&raw.only, &raw.except);
        Some(State {
            title: raw.title.clone(),
            identify: identify?,
            expect,
            forbid,
            condition,
        })
    }

    fn identify(&mut self, raw: &Spanned<RawIdentify>) -> Option<Identify> {
        let all = self.matchers(&raw.value.all);
        let any = self.matchers(&raw.value.any);
        let none = self.matchers(&raw.value.none);
        let identify = Identify::new(all, any, none);
        if identify.is_none() {
            self.report(raw.referenced, Problem::EmptyIdentify);
        }
        identify
    }

    fn matchers(&mut self, raw: &[Spanned<RawMatcher>]) -> Vec<Matcher> {
        raw.iter()
            .filter_map(|matcher| self.matcher(matcher))
            .collect()
    }

    fn tree_matchers(&mut self, raw: &[Spanned<RawMatcher>], key: &'static str) -> Vec<Matcher> {
        raw.iter()
            .filter_map(|raw| {
                let matcher = self.matcher(raw)?;
                if matcher.hittable().is_some() {
                    self.report(raw.referenced, Problem::HittableInTreeCheck(key));
                }
                Some(matcher)
            })
            .collect()
    }

    fn matcher(&mut self, raw: &Spanned<RawMatcher>) -> Option<Matcher> {
        if raw.value.0.label.is_some() {
            self.labels.push(raw.referenced);
        }
        Matcher::try_from(raw.value.0.clone())
            .map_err(|error| self.report(raw.referenced, error))
            .ok()
    }

    fn condition(&mut self, only: &RawTraits, except: &RawTraits) -> Condition {
        Condition {
            only: self.traits(only),
            except: self.traits(except),
        }
    }

    fn traits(&mut self, raw: &RawTraits) -> Vec<Trait> {
        let mut traits = Vec::new();
        for (key, value) in raw {
            let known = self
                .known_traits
                .is_none_or(|known| known.contains(&(*key, value.value.clone())));
            if !known {
                self.report(
                    value.referenced,
                    Problem::UnknownTrait {
                        key: *key,
                        value: value.value.clone(),
                    },
                );
            }
            traits.push(Trait {
                key: *key,
                value: value.value.clone(),
            });
        }
        traits
    }

    fn transition(&mut self, raw: &Spanned<RawTransition>) -> Option<Transition> {
        let from = self.local_state(&raw.value.from);
        let to = self.reference(&raw.value.to);
        let name = &raw.value.name;
        let actions: Vec<Option<Action>> = raw
            .value
            .actions
            .iter()
            .map(|action| self.action(name, action))
            .collect();
        let condition = self.condition(&raw.value.only, &raw.value.except);
        Some(Transition {
            key: EdgeKey {
                from: from?,
                name: name.clone(),
                to: to?,
            },
            actions: actions.into_iter().collect::<Option<_>>()?,
            condition,
            at: position(raw.referenced),
        })
    }

    fn action(&mut self, transition: &str, raw: &Spanned<RawAction>) -> Option<Action> {
        let action = &raw.value;
        let verbs: Vec<&'static str> = [
            ("tap", action.tap.is_some()),
            ("type", action.type_.is_some()),
            ("swipe", action.swipe.is_some()),
            ("back", action.back.is_some()),
            ("wait", action.wait.is_some()),
        ]
        .into_iter()
        .filter_map(|(verb, present)| present.then_some(verb))
        .collect();
        let mut problems = Vec::new();
        match verbs.as_slice() {
            [] => problems.push(ActionProblem::NoVerb),
            [verb] => problems.extend(action.stray_keys(verb)),
            _ => problems.push(ActionProblem::ManyVerbs(verbs.clone())),
        }
        if action.type_.is_some() && action.text.is_none() {
            problems.push(ActionProblem::MissingText);
        }
        if action.back == Some(false) {
            problems.push(ActionProblem::BackFalse);
        }
        let tap = action.tap.as_ref().map(|target| self.matcher(target));
        let typed = action.type_.as_ref().map(|target| self.matcher(target));
        let on = action.on.as_ref().map(|target| self.matcher(target));
        let wait = action.wait.as_ref().map(|target| {
            let matcher = self.matcher(target)?;
            let has_checks = [action.forbid.as_ref(), action.expect.as_ref()]
                .into_iter()
                .flatten()
                .any(|checks| !checks.is_empty());
            if has_checks && matcher.hittable().is_some() {
                self.report(
                    target.referenced,
                    Problem::HittableInTreeCheck("checked wait target"),
                );
            }
            Some(matcher)
        });
        if !problems.is_empty() {
            for problem in problems {
                self.report(
                    raw.referenced,
                    Problem::Action {
                        transition: transition.to_owned(),
                        problem,
                    },
                );
            }
            return None;
        }
        Some(match (tap, typed, action.swipe, wait) {
            (Some(target), ..) => Action::Tap { target: target? },
            (_, Some(target), ..) => Action::Type {
                target: target?,
                text: action.text.clone()?,
                secure: action.secure.unwrap_or(false),
            },
            (_, _, Some(direction), _) => Action::Swipe {
                direction,
                on: on.flatten(),
            },
            (_, _, _, Some(target)) => Action::Wait {
                target: target?,
                present: action.present.unwrap_or(true),
                forbid: self
                    .tree_matchers(action.forbid.as_deref().unwrap_or_default(), "wait forbid"),
                expect: self
                    .tree_matchers(action.expect.as_deref().unwrap_or_default(), "wait expect"),
            },
            (None, None, None, None) => Action::Back,
        })
    }

    fn own_state(&mut self, raw: &Spanned<String>) -> Option<StateId> {
        let id = StateId::parse(&raw.value)
            .map_err(|error| self.report(raw.referenced, error))
            .ok()?;
        let state = StateRef {
            context: self.context.clone(),
            state: id,
        };
        self.reference_exists(raw.referenced, state)
            .map(|state| state.state)
    }

    fn local_state(&mut self, raw: &Spanned<String>) -> Option<StateRef> {
        let state = self.reference(raw)?;
        if state.context != self.context {
            self.report(raw.referenced, Problem::ForeignFrom(state));
            return None;
        }
        Some(state)
    }

    fn reference(&mut self, raw: &Spanned<String>) -> Option<StateRef> {
        let state = StateRef::resolve(&raw.value, &self.context)
            .map_err(|error| self.report(raw.referenced, error))
            .ok()?;
        self.reference_exists(raw.referenced, state)
    }

    fn reference_exists(&mut self, at: Location, state: StateRef) -> Option<StateRef> {
        match self.catalog.contexts.get(&state.context) {
            Some((_, states)) if states.contains(&state.state) => Some(state),
            Some(_) => {
                self.report(at, Problem::UnknownState(state));
                None
            }
            None if self.lenient_contexts => None,
            None => {
                self.report(at, Problem::UnknownContext(state.context));
                None
            }
        }
    }
}

struct Pairs<K, V>(Vec<(K, V)>);

impl<'de, K: Deserialize<'de>, V: Deserialize<'de>> Deserialize<'de> for Pairs<K, V> {
    fn deserialize<D: de::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct PairsVisitor<K, V>(PhantomData<(K, V)>);

        impl<'de, K: Deserialize<'de>, V: Deserialize<'de>> Visitor<'de> for PairsVisitor<K, V> {
            type Value = Pairs<K, V>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a map")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut pairs = Vec::new();
                while let Some(pair) = map.next_entry()? {
                    pairs.push(pair);
                }
                Ok(Pairs(pairs))
            }
        }

        deserializer.deserialize_map(PairsVisitor(PhantomData))
    }
}

struct RawMatcher(MatcherFields);

impl<'de> Deserialize<'de> for RawMatcher {
    fn deserialize<D: de::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct MatcherVisitor;

        impl<'de> Visitor<'de> for MatcherVisitor {
            type Value = RawMatcher;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("an element id or a matcher map")
            }

            fn visit_str<E: de::Error>(self, id: &str) -> Result<RawMatcher, E> {
                Ok(RawMatcher(MatcherFields {
                    id: Some(
                        StringMatcher::exact(id.to_owned())
                            .map_err(|error: E| E::custom(format!("id: {error}")))?,
                    ),
                    ..MatcherFields::default()
                }))
            }

            fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<RawMatcher, A::Error> {
                MatcherFields::deserialize(de::value::MapAccessDeserializer::new(map))
                    .map(RawMatcher)
            }
        }

        deserializer.deserialize_any(MatcherVisitor)
    }
}

type RawTraits = BTreeMap<TraitKey, Spanned<String>>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawProfiles {
    toolchain: Spanned<String>,
    profiles: Spanned<Pairs<Spanned<String>, RawProfile>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawProfile {
    platform: Platform,
    language: String,
    app_language: Option<String>,
    region: String,
    text_size: TextSize,
    #[serde(default)]
    appearance: Appearance,
    status_bar_time: Option<String>,
    #[serde(default)]
    launch: Vec<String>,
    #[serde(default)]
    mask: Vec<PixelRect>,
    #[serde(default)]
    tolerance: u8,
}

impl RawProfile {
    fn traits(&self) -> [(TraitKey, String); 5] {
        [
            (TraitKey::Platform, self.platform.as_str().to_owned()),
            (TraitKey::Language, self.language.clone()),
            (TraitKey::Region, self.region.clone()),
            (TraitKey::TextSize, self.text_size.as_str().to_owned()),
            (TraitKey::Appearance, self.appearance.as_str().to_owned()),
        ]
    }

    fn into_profile(self, id: ProfileId) -> Profile {
        Profile {
            id,
            platform: self.platform,
            app_language: self.app_language.unwrap_or_else(|| self.language.clone()),
            language: self.language,
            region: self.region,
            text_size: self.text_size,
            appearance: self.appearance,
            status_bar_time: self.status_bar_time,
            launch: self.launch,
            mask: self.mask,
            tolerance: self.tolerance,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawContext {
    context: Spanned<String>,
    title: String,
    language: Option<String>,
    #[serde(default)]
    isolated: bool,
    entries: Spanned<Pairs<Spanned<String>, Spanned<RawEntry>>>,
    states: Pairs<Spanned<String>, RawState>,
    #[serde(default)]
    transitions: Vec<Spanned<RawTransition>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawEntry {
    launch: Option<Vec<String>>,
    via: Option<Spanned<String>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawState {
    title: String,
    identify: Spanned<RawIdentify>,
    #[serde(default)]
    expect: Vec<Spanned<RawMatcher>>,
    #[serde(default)]
    forbid: Vec<Spanned<RawMatcher>>,
    #[serde(default)]
    only: RawTraits,
    #[serde(default)]
    except: RawTraits,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawIdentify {
    #[serde(default)]
    all: Vec<Spanned<RawMatcher>>,
    #[serde(default)]
    any: Vec<Spanned<RawMatcher>>,
    #[serde(default)]
    none: Vec<Spanned<RawMatcher>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTransition {
    from: Spanned<String>,
    to: Spanned<String>,
    name: String,
    #[serde(rename = "do")]
    actions: Vec<Spanned<RawAction>>,
    #[serde(default)]
    only: RawTraits,
    #[serde(default)]
    except: RawTraits,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawAction {
    tap: Option<Spanned<RawMatcher>>,
    #[serde(rename = "type")]
    type_: Option<Spanned<RawMatcher>>,
    text: Option<String>,
    secure: Option<bool>,
    swipe: Option<Direction>,
    on: Option<Spanned<RawMatcher>>,
    back: Option<bool>,
    wait: Option<Spanned<RawMatcher>>,
    present: Option<bool>,
    #[serde(default, deserialize_with = "present_matchers")]
    forbid: Option<Vec<Spanned<RawMatcher>>>,
    #[serde(default, deserialize_with = "present_matchers")]
    expect: Option<Vec<Spanned<RawMatcher>>>,
}

fn present_matchers<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Vec<Spanned<RawMatcher>>>, D::Error> {
    Vec::deserialize(deserializer).map(Some)
}

impl RawAction {
    fn stray_keys(&self, verb: &'static str) -> Vec<ActionProblem> {
        [
            ("text", self.text.is_some(), "type"),
            ("secure", self.secure.is_some(), "type"),
            ("on", self.on.is_some(), "swipe"),
            ("present", self.present.is_some(), "wait"),
            ("forbid", self.forbid.is_some(), "wait"),
            ("expect", self.expect.is_some(), "wait"),
        ]
        .into_iter()
        .filter(|(_, present, owner)| *present && *owner != verb)
        .map(|(key, ..)| ActionProblem::Stray { key, verb })
        .collect()
    }
}
