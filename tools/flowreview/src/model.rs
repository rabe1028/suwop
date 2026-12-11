use serde::de::{self, DeserializeSeed, EnumAccess, VariantAccess, Visitor};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdKind {
    Context,
    State,
    Profile,
    StateRef,
}

impl IdKind {
    fn allows(self, c: char) -> bool {
        match self {
            Self::Context | Self::Profile => {
                c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'
            }
            Self::State => c.is_ascii_alphanumeric() || c == '_' || c == '-',
            Self::StateRef => false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvalidId {
    pub kind: IdKind,
    pub text: String,
}

impl fmt::Display for InvalidId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = &self.text;
        match self.kind {
            IdKind::Context => write!(
                f,
                "`{text}` is not a context id; use lowercase letters, digits and hyphens"
            ),
            IdKind::Profile => write!(
                f,
                "`{text}` is not a profile id; use lowercase letters, digits and hyphens"
            ),
            IdKind::State => {
                write!(
                    f,
                    "`{text}` is not a state id; use letters, digits, underscores and hyphens"
                )
            }
            IdKind::StateRef => write!(f, "`{text}` is not a state reference; write context/state"),
        }
    }
}

fn validate(kind: IdKind, text: &str) -> Result<String, InvalidId> {
    if !text.is_empty() && text.chars().all(|c| kind.allows(c)) {
        Ok(text.to_owned())
    } else {
        Err(InvalidId {
            kind,
            text: text.to_owned(),
        })
    }
}

macro_rules! identifier {
    ($name:ident, $kind:expr) => {
        #[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(try_from = "String", into = "String")]
        pub struct $name(String);

        impl $name {
            pub fn parse(text: &str) -> Result<Self, InvalidId> {
                validate($kind, text).map(Self)
            }

            #[must_use]
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl TryFrom<String> for $name {
            type Error = InvalidId;

            fn try_from(text: String) -> Result<Self, InvalidId> {
                Self::parse(&text)
            }
        }

        impl From<$name> for String {
            fn from(id: $name) -> String {
                id.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }
    };
}

identifier!(ContextId, IdKind::Context);
identifier!(StateId, IdKind::State);
identifier!(ProfileId, IdKind::Profile);

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct StateRef {
    pub context: ContextId,
    pub state: StateId,
}

impl StateRef {
    pub fn parse(text: &str) -> Result<Self, InvalidId> {
        match text.split_once('/') {
            Some((context, state)) => Ok(Self {
                context: ContextId::parse(context)?,
                state: StateId::parse(state)?,
            }),
            None => Err(InvalidId {
                kind: IdKind::StateRef,
                text: text.to_owned(),
            }),
        }
    }

    pub fn resolve(text: &str, local: &ContextId) -> Result<Self, InvalidId> {
        if text.contains('/') {
            Self::parse(text)
        } else {
            Ok(Self {
                context: local.clone(),
                state: StateId::parse(text)?,
            })
        }
    }
}

impl TryFrom<String> for StateRef {
    type Error = InvalidId;

    fn try_from(text: String) -> Result<Self, InvalidId> {
        Self::parse(&text)
    }
}

impl From<StateRef> for String {
    fn from(state: StateRef) -> String {
        state.to_string()
    }
}

impl fmt::Display for StateRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.context, self.state)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EdgeKey {
    pub from: StateRef,
    pub name: String,
    pub to: StateRef,
}

impl fmt::Display for EdgeKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "\"{}\" from {} to {}", self.name, self.from, self.to)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Position {
    pub line: u64,
    pub column: u64,
}

pub(crate) type LaunchSets = BTreeMap<ContextId, BTreeSet<Vec<String>>>;

#[derive(Debug)]
pub struct Spec {
    pub contexts: BTreeMap<ContextId, Context>,
    pub profiles: BTreeMap<ProfileId, Profile>,
    pub toolchain: Toolchain,
    pub(crate) launch_sets: LaunchSets,
}

impl Spec {
    #[must_use]
    pub fn state(&self, at: &StateRef) -> Option<&State> {
        self.contexts.get(&at.context)?.states.get(&at.state)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Toolchain {
    pub xcode: String,
    pub runtime: String,
    pub device: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Profile {
    pub id: ProfileId,
    pub platform: Platform,
    pub language: String,
    #[serde(skip)]
    pub app_language: String,
    pub region: String,
    pub text_size: TextSize,
    pub appearance: Appearance,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status_bar_time: Option<String>,
    pub launch: Vec<String>,
    pub mask: Vec<PixelRect>,
    #[serde(skip)]
    pub tolerance: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PixelRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl Profile {
    #[must_use]
    pub fn trait_value(&self, key: TraitKey) -> &str {
        match key {
            TraitKey::Platform => self.platform.as_str(),
            TraitKey::Language => &self.language,
            TraitKey::Region => &self.region,
            TraitKey::TextSize => self.text_size.as_str(),
            TraitKey::Appearance => self.appearance.as_str(),
        }
    }
}

macro_rules! keyword {
    ($(#[$meta:meta])* $name:ident { $($(#[$vmeta:meta])* $variant:ident = $text:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        pub enum $name {
            $($(#[$vmeta])* #[serde(rename = $text)] $variant),+
        }

        impl $name {
            #[must_use]
            pub fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $text),+
                }
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(self.as_str())
            }
        }
    };
}

keyword!(Platform { Ios = "ios", Macos = "macos" });

keyword!(TextSize {
    ExtraSmall = "XS",
    Small = "S",
    Medium = "M",
    Large = "L",
    ExtraLarge = "XL",
    ExtraExtraLarge = "XXL",
    ExtraExtraExtraLarge = "XXXL",
    Ax1 = "AX1",
    Ax2 = "AX2",
    Ax3 = "AX3",
    Ax4 = "AX4",
    Ax5 = "AX5",
});

keyword!(
    #[derive(Default)]
    Appearance {
        #[default]
        Light = "light",
        Dark = "dark",
    }
);

keyword!(TraitKey {
    Platform = "platform",
    Language = "language",
    Region = "region",
    TextSize = "text_size",
    Appearance = "appearance",
});

keyword!(Direction { Up = "up", Down = "down", Left = "left", Right = "right" });

keyword!(Role {
    Other = "other",
    Application = "application",
    Group = "group",
    Window = "window",
    Sheet = "sheet",
    Drawer = "drawer",
    Alert = "alert",
    Dialog = "dialog",
    Button = "button",
    RadioButton = "radioButton",
    RadioGroup = "radioGroup",
    CheckBox = "checkBox",
    DisclosureTriangle = "disclosureTriangle",
    PopUpButton = "popUpButton",
    ComboBox = "comboBox",
    MenuButton = "menuButton",
    ToolbarButton = "toolbarButton",
    Popover = "popover",
    Keyboard = "keyboard",
    Key = "key",
    NavigationBar = "navigationBar",
    TabBar = "tabBar",
    TabGroup = "tabGroup",
    Toolbar = "toolbar",
    StatusBar = "statusBar",
    Table = "table",
    TableRow = "tableRow",
    TableColumn = "tableColumn",
    Outline = "outline",
    OutlineRow = "outlineRow",
    Browser = "browser",
    CollectionView = "collectionView",
    Slider = "slider",
    PageIndicator = "pageIndicator",
    ProgressIndicator = "progressIndicator",
    ActivityIndicator = "activityIndicator",
    SegmentedControl = "segmentedControl",
    Picker = "picker",
    PickerWheel = "pickerWheel",
    Switch = "switch",
    Toggle = "toggle",
    Link = "link",
    Image = "image",
    Icon = "icon",
    SearchField = "searchField",
    ScrollView = "scrollView",
    ScrollBar = "scrollBar",
    StaticText = "staticText",
    TextField = "textField",
    SecureTextField = "secureTextField",
    DatePicker = "datePicker",
    TextView = "textView",
    Menu = "menu",
    MenuItem = "menuItem",
    MenuBar = "menuBar",
    MenuBarItem = "menuBarItem",
    Map = "map",
    WebView = "webView",
    IncrementArrow = "incrementArrow",
    DecrementArrow = "decrementArrow",
    Timeline = "timeline",
    RatingIndicator = "ratingIndicator",
    ValueIndicator = "valueIndicator",
    SplitGroup = "splitGroup",
    Splitter = "splitter",
    RelevanceIndicator = "relevanceIndicator",
    ColorWell = "colorWell",
    HelpTag = "helpTag",
    Matte = "matte",
    DockItem = "dockItem",
    Ruler = "ruler",
    RulerMarker = "rulerMarker",
    Grid = "grid",
    LevelIndicator = "levelIndicator",
    Cell = "cell",
    LayoutArea = "layoutArea",
    LayoutItem = "layoutItem",
    Handle = "handle",
    Stepper = "stepper",
    Tab = "tab",
    TouchBar = "touchBar",
    StatusItem = "statusItem",
});

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trait {
    pub key: TraitKey,
    pub value: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Condition {
    pub only: Vec<Trait>,
    pub except: Vec<Trait>,
}

impl Condition {
    #[must_use]
    pub fn is_unconditional(&self) -> bool {
        self.only.is_empty() && self.except.is_empty()
    }

    #[must_use]
    pub fn admits(&self, profile: &Profile) -> bool {
        let has = |t: &Trait| profile.trait_value(t.key) == t.value;
        self.only.iter().all(has) && (self.except.is_empty() || !self.except.iter().all(has))
    }
}

#[derive(Debug)]
pub struct Context {
    pub id: ContextId,
    pub file: PathBuf,
    pub title: String,
    pub language: Option<String>,
    pub isolated: bool,
    pub entries: BTreeMap<StateId, Entry>,
    pub states: BTreeMap<StateId, State>,
    pub transitions: Vec<Transition>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub route: EntryRoute,
    pub at: Option<Position>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EntryRoute {
    Launch(Vec<String>),
    Via(StateRef),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct State {
    pub title: String,
    pub identify: Identify,
    pub expect: Vec<Matcher>,
    pub forbid: Vec<Matcher>,
    pub condition: Condition,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Identify {
    all: Vec<Matcher>,
    any: Vec<Matcher>,
    none: Vec<Matcher>,
}

impl Identify {
    #[must_use]
    pub fn new(all: Vec<Matcher>, any: Vec<Matcher>, none: Vec<Matcher>) -> Option<Self> {
        if all.is_empty() && any.is_empty() && none.is_empty() {
            None
        } else {
            Some(Self { all, any, none })
        }
    }

    #[must_use]
    pub fn all(&self) -> &[Matcher] {
        &self.all
    }

    #[must_use]
    pub fn any(&self) -> &[Matcher] {
        &self.any
    }

    #[must_use]
    pub fn none(&self) -> &[Matcher] {
        &self.none
    }

    pub fn matchers(&self) -> impl Iterator<Item = &Matcher> {
        self.all.iter().chain(&self.any).chain(&self.none)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(untagged)]
pub enum StringMatcher {
    Exact(String),
    Contains { contains: String },
    Prefix { prefix: String },
}

impl StringMatcher {
    pub(crate) fn exact<E: de::Error>(text: String) -> Result<Self, E> {
        nonempty(text).map(Self::Exact)
    }

    #[must_use]
    pub fn matches(&self, candidate: &str) -> bool {
        match self {
            Self::Exact(text) => candidate == text,
            Self::Contains { contains } => candidate.contains(contains),
            Self::Prefix { prefix } => candidate.starts_with(prefix),
        }
    }
}

fn nonempty<E: de::Error>(text: String) -> Result<String, E> {
    if text.is_empty() {
        Err(E::custom("matcher text cannot be empty"))
    } else {
        Ok(text)
    }
}

impl<'de> Deserialize<'de> for StringMatcher {
    fn deserialize<D: de::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct StringMatcherVisitor;

        impl<'de> Visitor<'de> for StringMatcherVisitor {
            type Value = StringMatcher;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a string or a map with exactly one of contains and prefix")
            }

            fn visit_enum<A: EnumAccess<'de>>(self, input: A) -> Result<Self::Value, A::Error> {
                let (name, variant) = input.variant::<String>()?;
                let mut has_payload = false;
                let result = variant.newtype_variant_seed(PatternPayload {
                    name: &name,
                    present: &mut has_payload,
                });
                if has_payload {
                    result
                } else {
                    StringMatcher::exact(name)
                }
            }
        }

        // Not deserialize_any, which can coerce plain YAML text to numbers or booleans.
        deserializer.deserialize_enum("StringMatcher", &[], StringMatcherVisitor)
    }
}

struct PatternPayload<'a> {
    name: &'a str,
    present: &'a mut bool,
}

impl<'de> DeserializeSeed<'de> for PatternPayload<'_> {
    type Value = StringMatcher;

    fn deserialize<D: de::Deserializer<'de>>(
        self,
        deserializer: D,
    ) -> Result<Self::Value, D::Error> {
        *self.present = true;
        match self.name {
            "contains" => Ok(StringMatcher::Contains {
                contains: nonempty(String::deserialize(deserializer)?)?,
            }),
            "prefix" => Ok(StringMatcher::Prefix {
                prefix: nonempty(String::deserialize(deserializer)?)?,
            }),
            key => Err(de::Error::unknown_field(key, &["contains", "prefix"])),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "MatcherFields")]
pub struct Matcher {
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<StringMatcher>,
    #[serde(skip_serializing_if = "Option::is_none")]
    role: Option<Role>,
    #[serde(skip_serializing_if = "Option::is_none")]
    label: Option<StringMatcher>,
    #[serde(skip_serializing_if = "Option::is_none")]
    value: Option<StringMatcher>,
    #[serde(skip_serializing_if = "Option::is_none")]
    enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    hittable: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    selected: Option<bool>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MatcherFields {
    #[serde(default, deserialize_with = "MatcherFields::read_id")]
    pub id: Option<StringMatcher>,
    #[serde(default, deserialize_with = "MatcherFields::read_role")]
    pub role: Option<Role>,
    #[serde(default, deserialize_with = "MatcherFields::read_label")]
    pub label: Option<StringMatcher>,
    #[serde(default, deserialize_with = "MatcherFields::read_value")]
    pub value: Option<StringMatcher>,
    #[serde(default, deserialize_with = "MatcherFields::read_enabled")]
    pub enabled: Option<bool>,
    #[serde(default, deserialize_with = "MatcherFields::read_hittable")]
    pub hittable: Option<bool>,
    #[serde(default, deserialize_with = "MatcherFields::read_selected")]
    pub selected: Option<bool>,
}

impl MatcherFields {
    fn read_id<'de, D: de::Deserializer<'de>>(de: D) -> Result<Option<StringMatcher>, D::Error> {
        read_matcher_field(de, "id")
    }

    fn read_role<'de, D: de::Deserializer<'de>>(de: D) -> Result<Option<Role>, D::Error> {
        read_matcher_field(de, "role")
    }

    fn read_label<'de, D: de::Deserializer<'de>>(de: D) -> Result<Option<StringMatcher>, D::Error> {
        read_matcher_field(de, "label")
    }

    fn read_value<'de, D: de::Deserializer<'de>>(de: D) -> Result<Option<StringMatcher>, D::Error> {
        read_matcher_field(de, "value")
    }

    fn read_enabled<'de, D: de::Deserializer<'de>>(de: D) -> Result<Option<bool>, D::Error> {
        read_matcher_field(de, "enabled")
    }

    fn read_hittable<'de, D: de::Deserializer<'de>>(de: D) -> Result<Option<bool>, D::Error> {
        read_matcher_field(de, "hittable")
    }

    fn read_selected<'de, D: de::Deserializer<'de>>(de: D) -> Result<Option<bool>, D::Error> {
        read_matcher_field(de, "selected")
    }
}

fn read_matcher_field<'de, T: Deserialize<'de>, D: de::Deserializer<'de>>(
    deserializer: D,
    field: &str,
) -> Result<Option<T>, D::Error> {
    // Not Option::deserialize: it reads an explicit null as an omitted field, which drops the check.
    T::deserialize(deserializer)
        .map(Some)
        .map_err(|error| de::Error::custom(format!("{field}: {error}")))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EmptyMatcher;

impl fmt::Display for EmptyMatcher {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a matcher names at least one of id, role and label")
    }
}

impl TryFrom<MatcherFields> for Matcher {
    type Error = EmptyMatcher;

    fn try_from(fields: MatcherFields) -> Result<Self, EmptyMatcher> {
        if fields.id.is_none() && fields.role.is_none() && fields.label.is_none() {
            return Err(EmptyMatcher);
        }
        Ok(Self {
            id: fields.id,
            role: fields.role,
            label: fields.label,
            value: fields.value,
            enabled: fields.enabled,
            hittable: fields.hittable,
            selected: fields.selected,
        })
    }
}

impl Matcher {
    #[must_use]
    pub fn id(&self) -> Option<&StringMatcher> {
        self.id.as_ref()
    }

    #[must_use]
    pub fn role(&self) -> Option<Role> {
        self.role
    }

    #[must_use]
    pub fn label(&self) -> Option<&StringMatcher> {
        self.label.as_ref()
    }

    #[must_use]
    pub fn value(&self) -> Option<&StringMatcher> {
        self.value.as_ref()
    }

    #[must_use]
    pub fn enabled(&self) -> Option<bool> {
        self.enabled
    }

    #[must_use]
    pub fn hittable(&self) -> Option<bool> {
        self.hittable
    }

    #[must_use]
    pub fn selected(&self) -> Option<bool> {
        self.selected
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Transition {
    pub key: EdgeKey,
    pub actions: Vec<Action>,
    pub condition: Condition,
    pub at: Option<Position>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Action {
    Tap {
        target: Matcher,
    },
    Type {
        target: Matcher,
        text: String,
        secure: bool,
    },
    Swipe {
        direction: Direction,
        #[serde(skip_serializing_if = "Option::is_none")]
        on: Option<Matcher>,
    },
    Back,
    Wait {
        target: Matcher,
        present: bool,
        #[serde(skip_serializing_if = "Vec::is_empty")]
        forbid: Vec<Matcher>,
        #[serde(skip_serializing_if = "Vec::is_empty")]
        expect: Vec<Matcher>,
    },
}
