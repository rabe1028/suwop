use crate::model::{
    ContextId, EdgeKey, EmptyMatcher, InvalidId, Position, ProfileId, StateRef, TraitKey,
};
use std::fmt;
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub file: PathBuf,
    pub position: Option<Position>,
    pub problem: Problem,
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.file.display())?;
        if let Some(Position { line, column }) = self.position {
            write!(f, ":{line}:{column}")?;
        }
        write!(f, ": {}", self.problem)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    Read(String),
    Yaml(String),
    Json(String),
    MissingToolchain(PathBuf),
    NoProfiles,
    InvalidId(InvalidId),
    DuplicateContext {
        context: ContextId,
        first: PathBuf,
    },
    UnknownContext(ContextId),
    UnknownState(StateRef),
    ForeignFrom(StateRef),
    NoEntries,
    EntryShape,
    TransitionIntoIsolatedContext {
        edge: EdgeKey,
        missing_launch: Vec<String>,
    },
    EmptyIdentify,
    EmptyMatcher,
    HittableInTreeCheck(&'static str),
    LabelWithoutLanguage,
    UnknownTrait {
        key: TraitKey,
        value: String,
    },
    Action {
        transition: String,
        problem: ActionProblem,
    },
    DuplicateTransition(EdgeKey),
    Unreachable {
        profile: ProfileId,
        transition: EdgeKey,
    },
    ViaUnreachable {
        profile: ProfileId,
        entry: StateRef,
        via: StateRef,
    },
    NoBridge {
        profile: ProfileId,
        entry: StateRef,
        via: StateRef,
    },
    ViaCycle {
        entry: StateRef,
    },
    LanguageMismatch {
        language: String,
        profile: ProfileId,
        app_language: String,
    },
}

impl From<InvalidId> for Problem {
    fn from(error: InvalidId) -> Self {
        Self::InvalidId(error)
    }
}

impl From<EmptyMatcher> for Problem {
    fn from(_: EmptyMatcher) -> Self {
        Self::EmptyMatcher
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Read(message) => write!(f, "cannot read: {message}"),
            Self::Yaml(message) | Self::Json(message) => f.write_str(message),
            Self::MissingToolchain(path) => {
                write!(f, "toolchain file {} does not exist", path.display())
            }
            Self::NoProfiles => f.write_str("profiles declares no profile"),
            Self::InvalidId(error) => error.fmt(f),
            Self::DuplicateContext { context, first } => {
                write!(
                    f,
                    "context {context} is already declared in {}",
                    first.display()
                )
            }
            Self::UnknownContext(context) => write!(f, "no file declares context {context}"),
            Self::UnknownState(state) => {
                write!(f, "context {} has no state {}", state.context, state.state)
            }
            Self::ForeignFrom(state) => write!(
                f,
                "`from` names {state} in another context; declare the transition in that context's file"
            ),
            Self::NoEntries => f.write_str("a context needs at least one entry"),
            Self::EntryShape => f.write_str("an entry needs exactly one of launch and via"),
            Self::TransitionIntoIsolatedContext {
                edge,
                missing_launch,
            } => {
                write!(
                    f,
                    "transition {edge} enters an isolated context whose launch set lacks {missing_launch:?}"
                )
            }
            Self::EmptyIdentify => {
                f.write_str("identify needs at least one matcher in all, any or none")
            }
            Self::EmptyMatcher => EmptyMatcher.fmt(f),
            Self::HittableInTreeCheck(key) => write!(f, "{key} matchers cannot use hittable"),
            Self::LabelWithoutLanguage => {
                f.write_str("a file that matches a label declares its language")
            }
            Self::UnknownTrait { key, value } => write!(f, "no profile has {key} {value}"),
            Self::Action {
                transition,
                problem,
            } => write!(f, "transition \"{transition}\": {problem}"),
            Self::DuplicateTransition(key) => write!(f, "transition {key} is declared twice"),
            Self::Unreachable {
                profile,
                transition,
            } => {
                write!(
                    f,
                    "on profile {profile}, no entry reaches transition {transition}"
                )
            }
            Self::ViaUnreachable {
                profile,
                entry,
                via,
            } => {
                write!(
                    f,
                    "on profile {profile}, entry {entry} goes through {via}, which no entry reaches"
                )
            }
            Self::NoBridge {
                profile,
                entry,
                via,
            } => {
                write!(
                    f,
                    "on profile {profile}, entry {entry} needs a transition from {via} to {entry}"
                )
            }
            Self::ViaCycle { entry } => {
                write!(f, "entry {entry} reaches itself through via entries")
            }
            Self::LanguageMismatch {
                language,
                profile,
                app_language,
            } => write!(
                f,
                "labels are in {language}, but profile {profile} has app_language {app_language}"
            ),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ActionProblem {
    NoVerb,
    ManyVerbs(Vec<&'static str>),
    Stray {
        key: &'static str,
        verb: &'static str,
    },
    MissingText,
    BackFalse,
}

impl fmt::Display for ActionProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoVerb => f.write_str("an action needs one of tap, type, swipe, back and wait"),
            Self::ManyVerbs(verbs) => write!(
                f,
                "an action has one verb, but this one has {}",
                verbs.join(", ")
            ),
            Self::Stray { key, verb } => write!(f, "`{key}` does not belong to a {verb} action"),
            Self::MissingText => f.write_str("a type action needs text"),
            Self::BackFalse => f.write_str("back takes only true"),
        }
    }
}

#[must_use]
pub fn sorted(diagnostics: Vec<Diagnostic>) -> Vec<Diagnostic> {
    let mut unique: Vec<Diagnostic> = Vec::with_capacity(diagnostics.len());
    for diagnostic in diagnostics {
        if !unique.contains(&diagnostic) {
            unique.push(diagnostic);
        }
    }
    unique.sort_by(|a, b| (&a.file, a.position).cmp(&(&b.file, b.position)));
    unique
}
