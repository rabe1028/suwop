use super::*;
use crate::queries;
use suwop_core::{
    browser::BrowserOptions,
    metadata::{AssetMetadata, AssetMetadataEntry, MetadataOutcome, MetadataRecord},
    query::PhotoDetail,
    session::SessionSnapshot,
};

const EDIT: &str = "aaaa1111-2222-4333-8444-555566667777";
const UNDO: &str = "bbbb1111-2222-4333-8444-555566667777";

/// One photo at a provider, with the facts that Apple Photos and Immich both keep.
struct Library {
    asset: StoredAsset,
    facts: AssetMetadata,
    readable: bool,
    writes: Vec<String>,
    meanwhile: Option<fn(&mut AssetMetadata)>,
    refuse_tags: bool,
    lose_attachment: bool,
    permissions: Vec<&'static str>,
    foreign_id: Option<&'static str>,
    sent: Vec<String>,
    tags: Vec<String>,
}
impl Library {
    fn new(provider: Provider) -> Self {
        Self {
            asset: asset(provider),
            facts: AssetMetadata {
                rating: Some(2),
                caption: Some("元の説明".into()),
                keywords: Some(vec!["山".into(), "旅行".into()]),
                city: Some("京都市".into()),
                ..Default::default()
            },
            readable: true,
            writes: vec![],
            meanwhile: None,
            refuse_tags: false,
            lose_attachment: false,
            permissions: vec!["all"],
            foreign_id: None,
            sent: vec![],
            tags: vec!["山".into(), "旅行".into()],
        }
    }
    fn keywords(&mut self) -> &mut Vec<String> {
        self.facts.keywords.get_or_insert_default()
    }
    fn written(&mut self, write: String) {
        self.writes.push(write);
        self.asset.revision = format!("write-{}", self.writes.len());
        if let Some(meanwhile) = self.meanwhile.take() {
            meanwhile(&mut self.facts);
        }
    }
    fn described(&self) -> Value {
        let facts = self.readable.then_some(&self.facts);
        json!([{ "asset": self.asset, "metadata": facts }])
    }
    fn handle(&mut self, operation: &ShellOperation) -> Result<Value, String> {
        match operation {
            ShellOperation::AppleMetadataObserve { .. } => Ok(self.described()),
            ShellOperation::AppleMetadataBatchVerified { members } => {
                self.change(&members[0].change);
                self.written(format!("{:?}", members[0].change.action));
                Ok(self.described())
            }
            ShellOperation::Wait { .. } => Ok(Value::Null),
            ShellOperation::Http(request) => {
                let path = request
                    .url
                    .strip_prefix("https://server/api/")
                    .ok_or("unexpected server")?;
                if request.method != "GET" {
                    self.sent.push(format!("{} {path}", request.method));
                }
                if self.lose_attachment && request.method == "PUT" && path.ends_with("/assets") {
                    return Err("the answer was lost".into());
                }
                let refused = self.refuse_tags && path == "tags";
                let body = if refused {
                    Value::Null
                } else {
                    self.serve(&request.method, path, request.body.as_ref())?
                };
                serde_json::to_value(HttpResponse {
                    status: if refused { 403 } else { 200 },
                    body,
                    path: None,
                })
                .map_err(|e| e.to_string())
            }
            _ => Err("a label must not export, transfer or delete anything".into()),
        }
    }
    fn change(&mut self, change: &MetadataChange) {
        match change.action {
            MetadataAction::SetRating => self.facts.rating = change.rating,
            MetadataAction::SetCaption => self.facts.caption.clone_from(&change.caption),
            MetadataAction::EditKeywords => {
                let (added, removed) = (&change.added_keywords, &change.removed_keywords);
                self.keywords().retain(|word| !removed.contains(word));
                self.keywords().extend(added.iter().cloned());
            }
            _ => {
                self.asset.latitude = change.location.as_ref().map(|p| p.latitude);
                self.asset.longitude = change.location.as_ref().map(|p| p.longitude);
            }
        }
    }
    fn tag(&mut self, word: &str) -> Value {
        let index = self
            .tags
            .iter()
            .position(|tag| tag == word)
            .unwrap_or_else(|| {
                self.tags.push(word.into());
                self.tags.len() - 1
            });
        let id = format!("00000000-0000-4000-8000-{index:012}");
        json!({"id": self.foreign_id.map_or(id, str::to_owned), "value": word})
    }
    fn serve(&mut self, method: &str, path: &str, body: Option<&Value>) -> Result<Value, String> {
        match (method, path) {
            ("GET", "api-keys/me") => Ok(json!({ "permissions": self.permissions })),
            ("GET", _) if path.starts_with("asset-files") => Ok(json!([])),
            ("GET", _) => {
                assert_eq!(path, format!("assets/{ID}"));
                let words = self.keywords().clone();
                let tags: Vec<_> = words.iter().map(|word| self.tag(word)).collect();
                let mut asset = json!({"id":ID,"ownerId":USER,"type":"IMAGE","originalFileName":"photo.jpg",
                    "checksum":SHA,"fileCreatedAt":"1970-01-01T00:00:10Z",
                    "fileModifiedAt":"1970-01-01T00:00:10Z","updatedAt":self.asset.revision,
                    "isFavorite":true,"isOffline":false,"isTrashed":false,"isEdited":false,
                    "isExternal":false,"tags":tags,"exifInfo":{"fileSizeInByte":12,"latitude":1.0,
                        "longitude":2.0,"description":self.facts.caption,
                        "rating":self.facts.rating.filter(|stars| *stars > 0)}});
                if !self.readable {
                    let unread = asset.as_object_mut().and_then(|a| a.remove("tags"));
                    let exif = asset["exifInfo"].as_object_mut();
                    assert!(unread.is_some() && exif.is_some_and(|e| e.remove("rating").is_some()));
                }
                Ok(asset)
            }
            ("PUT", "assets") => {
                let body = body.ok_or("missing body")?;
                assert_eq!(body["ids"], json!([ID]));
                self.facts.rating = Some(match &body["rating"] {
                    Value::Null => 0,
                    stars => u8::try_from(stars.as_u64().ok_or("rating")?).map_err(|_| "rating")?,
                });
                self.written(format!("rating {}", body["rating"]));
                Ok(Value::Null)
            }
            ("PUT", _) if path.starts_with("assets/") => {
                let text = &body.ok_or("missing body")?["description"];
                self.facts.caption = Some(text.as_str().ok_or("description")?.into());
                self.written("description".into());
                Ok(Value::Null)
            }
            ("PUT", "tags") => {
                let words = body.ok_or("missing body")?["tags"].clone();
                let words: Vec<String> =
                    serde_json::from_value(words).map_err(|e| e.to_string())?;
                Ok(words.iter().map(|word| self.tag(word)).collect())
            }
            (method @ ("PUT" | "DELETE"), _) => {
                assert_eq!(body, Some(&json!({ "ids": [ID] })));
                let index = path
                    .strip_prefix("tags/00000000-0000-4000-8000-")
                    .and_then(|tail| tail.strip_suffix("/assets"))
                    .and_then(|index| index.parse::<usize>().ok())
                    .ok_or("unexpected route")?;
                let word = self.tags[index].clone();
                if method == "PUT" {
                    self.keywords().push(word.clone());
                } else {
                    self.keywords().retain(|other| *other != word);
                }
                self.written(format!("{method} {word}"));
                Ok(json!([{"id": ID, "success": true}]))
            }
            _ => Err(format!("unexpected request {method} {path}")),
        }
    }
}

fn drive(core: &TestCore, library: &mut Library, event: Event) -> Result<(), String> {
    let mut requests = core.process_event(event);
    while !requests.is_empty() {
        let Effect::Io(mut request) = requests.remove(0);
        let response = match library.handle(&request.operation) {
            Ok(value) => ShellResponse {
                value: Some(value),
                error: None,
            },
            Err(error) => ShellResponse {
                value: None,
                error: Some(error.into()),
            },
        };
        requests.extend(
            core.resolve(&mut request, response)
                .map_err(|e| e.to_string())?,
        );
    }
    Ok(())
}
fn edit(core: &TestCore, library: &mut Library, edit: MetadataEdit) -> Result<(), String> {
    let event = Event::EditMetadata {
        keys: vec![library.asset.key.clone()],
        edit,
        id: EDIT.into(),
    };
    drive(core, library, event)
}
fn undo(core: &TestCore, library: &mut Library) -> Result<(), String> {
    let event = Event::RestoreMetadata {
        id: UNDO.into(),
        operation_id: EDIT.into(),
        original: false,
    };
    drive(core, library, event)
}
fn record(core: &TestCore, id: &str) -> Result<MetadataRecord, String> {
    Ok(core
        .catalog
        .read(|tx| tx.journal::<MetadataRecord>(id))
        .map_err(|e| e.to_string())?
        .ok_or("missing record")?
        .value)
}
fn scanned(core: &TestCore, library: &Library) -> Result<(), String> {
    let entry = AssetMetadataEntry {
        key: library.asset.key.clone(),
        metadata: library.facts.clone(),
    };
    core.catalog
        .write(|tx| tx.put_metadata(&[entry]))
        .map(|_| ())
        .map_err(|e| format!("{e:?}"))
}
fn stored(core: &TestCore, library: &Library) -> Result<AssetMetadata, String> {
    core.catalog
        .read(|tx| tx.metadata(&library.asset.key))
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "missing facts".into())
}
fn finds(core: &TestCore, library: &Library, query: &str) -> Result<bool, String> {
    let session = match library.asset.key.provider {
        Provider::Apple => queries::session(),
        _ => SessionSnapshot {
            immich: Some((
                "remote".into(),
                Version {
                    major: 3,
                    minor: 2,
                    patch: 4,
                },
            )),
            ..queries::session()
        },
    };
    let spec = BrowserOptions {
        query: query.into(),
        ..Default::default()
    };
    let page = queries::page(&core.catalog, &session, spec).map_err(|e| e.to_string())?;
    Ok(!page.tiles.is_empty())
}
fn keywords(add: &[&str], remove: &[&str]) -> MetadataEdit {
    let words = |words: &[&str]| words.iter().map(|word| (*word).to_owned()).collect();
    MetadataEdit::Keywords {
        add: words(add),
        remove: words(remove),
    }
}

#[test]
fn ratings_are_written_verified_and_taken_back_at_both_providers() -> Result<(), String> {
    for provider in [Provider::Apple, Provider::Immich] {
        for stars in [0, 5] {
            let core = core(provider, ScanAccess::Full);
            let mut library = Library::new(provider);
            edit(&core, &mut library, MetadataEdit::Rating { stars })?;
            assert_eq!(core.view().error, None);
            assert_eq!(library.facts.rating, Some(stars));
            let saved = record(&core, EDIT)?;
            assert_eq!(saved.outcome, MetadataOutcome::VerifiedApplied);
            assert_eq!(saved.before[0].values.rating, Some(2));
            assert_eq!(saved.after[0].values.rating, Some(stars));
            undo(&core, &mut library)?;
            assert_eq!(core.view().error, None);
            assert_eq!(library.facts.rating, Some(2));
            assert_eq!(library.writes.len(), 2);
            assert_eq!(record(&core, UNDO)?.restores.as_deref(), Some(EDIT));
        }
    }
    Ok(())
}

#[test]
fn a_keyword_edit_and_its_undo_leave_words_added_elsewhere_alone() -> Result<(), String> {
    for provider in [Provider::Apple, Provider::Immich] {
        let core = core(provider, ScanAccess::Full);
        let mut library = Library::new(provider);
        library.meanwhile =
            Some(|facts| facts.keywords.get_or_insert_default().push("外部".into()));
        edit(&core, &mut library, keywords(&["海"], &["山"]))?;
        assert_eq!(core.view().error, None);
        assert_eq!(
            record(&core, EDIT)?.outcome,
            MetadataOutcome::VerifiedApplied
        );
        library.keywords().sort_unstable();
        assert_eq!(*library.keywords(), ["外部", "旅行", "海"]);
        undo(&core, &mut library)?;
        assert_eq!(core.view().error, None);
        library.keywords().sort_unstable();
        assert_eq!(*library.keywords(), ["外部", "山", "旅行"]);
    }
    Ok(())
}

#[test]
fn a_word_that_did_not_arrive_is_never_reported_as_saved() -> Result<(), String> {
    let core = core(Provider::Apple, ScanAccess::Full);
    let mut library = Library::new(Provider::Apple);
    library.meanwhile = Some(|facts| {
        facts
            .keywords
            .get_or_insert_default()
            .retain(|word| word != "海");
    });
    edit(&core, &mut library, keywords(&["海"], &[]))?;
    assert!(core.view().error.is_some());
    assert_eq!(
        record(&core, EDIT)?.outcome,
        MetadataOutcome::SubmittedUnknown
    );
    Ok(())
}

#[test]
fn an_edit_without_any_change_is_refused_before_it_is_recorded() -> Result<(), String> {
    let core = core(Provider::Apple, ScanAccess::Full);
    let mut library = Library::new(Provider::Apple);
    edit(&core, &mut library, keywords(&[], &[]))?;
    assert!(core.view().error.is_some());
    assert!(library.writes.is_empty() && record(&core, EDIT).is_err());
    Ok(())
}

#[test]
fn refused_tags_leave_the_photo_unchanged_and_editable() -> Result<(), String> {
    let core = core(Provider::Immich, ScanAccess::Full);
    let mut library = Library::new(Provider::Immich);
    library.refuse_tags = true;
    edit(&core, &mut library, keywords(&["海"], &[]))?;
    assert!(core.view().error.is_some());
    assert_eq!(library.writes, [] as [String; 0]);
    assert_eq!(record(&core, EDIT)?.outcome, MetadataOutcome::NotApplied);
    Ok(())
}

#[test]
fn the_photos_caption_and_the_text_of_this_app_stay_apart() -> Result<(), String> {
    let core = core(Provider::Apple, ScanAccess::Full);
    let mut library = Library::new(Provider::Apple);
    let own = MetadataEdit::Description {
        text: "アプリ内".into(),
    };
    edit(&core, &mut library, own)?;
    assert_eq!(core.view().error, None);
    assert_eq!(library.writes, [] as [String; 0]);
    let saved = record(&core, EDIT)?;
    let values = &saved.after[0].values;
    assert_eq!(values.description, "アプリ内");
    assert_eq!(values.caption.as_deref(), Some("元の説明"));

    let event = Event::EditMetadata {
        keys: vec![library.asset.key.clone()],
        edit: MetadataEdit::Caption {
            text: "提供元".into(),
        },
        id: UNDO.into(),
    };
    drive(&core, &mut library, event)?;
    assert_eq!(core.view().error, None);
    assert_eq!(library.facts.caption.as_deref(), Some("提供元"));
    let saved = record(&core, UNDO)?;
    let values = &saved.after[0].values;
    assert_eq!(values.description, "アプリ内");
    assert_eq!(values.caption.as_deref(), Some("提供元"));
    Ok(())
}

#[test]
fn a_caption_edit_belongs_to_apple_photos() -> Result<(), String> {
    let core = core(Provider::Immich, ScanAccess::Full);
    let mut library = Library::new(Provider::Immich);
    let caption = MetadataEdit::Caption { text: "x".into() };
    edit(&core, &mut library, caption)?;
    assert!(core.view().error.is_some());
    assert!(library.writes.is_empty() && record(&core, EDIT).is_err());
    Ok(())
}

/// Records from before ratings, keywords and captions were observed say nothing about them.
#[test]
fn undoing_an_older_record_keeps_labels_it_never_observed() -> Result<(), String> {
    let location = MetadataEdit::Location {
        latitude: "35".into(),
        longitude: "139".into(),
    };
    let text = MetadataEdit::Description {
        text: "新しい説明".into(),
    };
    for (provider, change) in [(Provider::Apple, location), (Provider::Immich, text)] {
        let core = core(provider, ScanAccess::Full);
        let mut library = Library::new(provider);
        let facts = library.facts.clone();
        scanned(&core, &library)?;
        library.readable = false;
        edit(&core, &mut library, change)?;
        assert_eq!(core.view().error, None);
        let saved = record(&core, EDIT)?;
        for witness in saved.before.iter().chain(&saved.after) {
            let values = &witness.values;
            assert!(values.rating.is_none() && values.caption.is_none());
            assert!(values.keywords.is_none());
        }
        library.readable = true;
        undo(&core, &mut library)?;
        assert_eq!(core.view().error, None);
        assert_eq!(library.asset.latitude, Some(1.0));
        assert_eq!(library.facts, facts);
        assert_eq!(library.writes.len(), 2);
    }
    Ok(())
}

#[test]
fn details_and_search_follow_an_edit_and_its_undo_at_once() -> Result<(), String> {
    let caption = |provider| match provider {
        Provider::Apple => MetadataEdit::Caption {
            text: "灯台の夕日".into(),
        },
        _ => MetadataEdit::Description {
            text: "灯台の夕日".into(),
        },
    };
    for provider in [Provider::Apple, Provider::Immich] {
        for (change, new, old) in [
            (caption(provider), "灯台", "元の説明"),
            (keywords(&["岬"], &["山"]), "岬", "山"),
        ] {
            let core = core(provider, ScanAccess::Full);
            let mut library = Library::new(provider);
            scanned(&core, &library)?;
            let before = stored(&core, &library)?;
            assert!(finds(&core, &library, old)? && !finds(&core, &library, new)?);
            edit(&core, &mut library, change)?;
            assert_eq!(core.view().error, None);
            assert!(finds(&core, &library, new)? && !finds(&core, &library, old)?);
            let after = stored(&core, &library)?;
            assert_eq!(after.caption, library.facts.caption);
            assert_eq!(after.city, before.city);
            undo(&core, &mut library)?;
            assert_eq!(core.view().error, None);
            assert!(finds(&core, &library, old)? && !finds(&core, &library, new)?);
            assert_eq!(stored(&core, &library)?.caption, before.caption);
        }
        let core = core(provider, ScanAccess::Full);
        let mut library = Library::new(provider);
        scanned(&core, &library)?;
        edit(&core, &mut library, MetadataEdit::Rating { stars: 5 })?;
        assert_eq!(stored(&core, &library)?.rating, Some(5));
        undo(&core, &mut library)?;
        assert_eq!(stored(&core, &library)?.rating, Some(2));
    }
    Ok(())
}

#[test]
fn the_text_of_this_app_is_shown_and_found_until_it_is_taken_back() -> Result<(), String> {
    let core = core(Provider::Apple, ScanAccess::Full);
    let mut library = Library::new(Provider::Apple);
    scanned(&core, &library)?;
    let shown = |core: &TestCore| {
        core.catalog
            .read(|tx| PhotoDetail { id: 1 }.read(tx, &queries::session(), 0))
            .map(|detail| detail.description)
            .map_err(|e| e.to_string())
    };
    let own = MetadataEdit::Description {
        text: "灯台の夕日".into(),
    };
    edit(&core, &mut library, own)?;
    assert_eq!(core.view().error, None);
    assert_eq!(shown(&core)?, "灯台の夕日");
    assert!(finds(&core, &library, "灯台")? && finds(&core, &library, "元の説明")?);
    undo(&core, &mut library)?;
    assert_eq!(core.view().error, None);
    assert_eq!(shown(&core)?, "");
    assert!(!finds(&core, &library, "灯台")? && finds(&core, &library, "元の説明")?);
    Ok(())
}

/// A value that a reading lacks is unknown, not gone.
#[test]
fn an_unreadable_value_keeps_what_the_library_said_before() -> Result<(), String> {
    for provider in [Provider::Apple, Provider::Immich] {
        let core = core(provider, ScanAccess::Full);
        let mut library = Library::new(provider);
        scanned(&core, &library)?;
        match provider {
            Provider::Apple => library.facts.keywords = None,
            _ => library.readable = false,
        }
        let text = "灯台".into();
        let change = match provider {
            Provider::Apple => MetadataEdit::Rating { stars: 5 },
            _ => MetadataEdit::Description { text },
        };
        edit(&core, &mut library, change)?;
        assert_eq!(core.view().error, None);
        let kept = stored(&core, &library)?;
        assert_eq!(kept.keywords, Some(vec!["山".into(), "旅行".into()]));
        assert_eq!(kept.city.as_deref(), Some("京都市"));
    }
    Ok(())
}

#[test]
fn a_caption_that_was_never_shown_is_not_overwritten() -> Result<(), String> {
    for provider in [Provider::Apple, Provider::Immich] {
        let core = core(provider, ScanAccess::Full);
        let mut library = Library::new(provider);
        scanned(&core, &library)?;
        library.facts.caption = Some("別の端末で書いた説明".into());
        let text = "上書き".to_owned();
        let change = match provider {
            Provider::Apple => MetadataEdit::Caption { text },
            _ => MetadataEdit::Description { text },
        };
        edit(&core, &mut library, change)?;
        assert!(core.view().error.is_some());
        assert!(library.writes.is_empty() && record(&core, EDIT).is_err());
    }
    Ok(())
}

#[test]
fn a_tag_whose_id_is_no_id_never_becomes_a_route() -> Result<(), String> {
    for change in [keywords(&[], &["山"]), keywords(&["海"], &["山"])] {
        let core = core(Provider::Immich, ScanAccess::Full);
        let mut library = Library::new(Provider::Immich);
        library.foreign_id = Some("../assets");
        edit(&core, &mut library, change)?;
        assert!(core.view().error.is_some());
        assert_eq!(library.sent, [] as [String; 0]);
        assert_eq!(record(&core, EDIT)?.outcome, MetadataOutcome::NotApplied);
    }
    Ok(())
}

#[test]
fn a_long_caption_can_be_edited_once_all_of_it_was_read() -> Result<(), String> {
    for provider in [Provider::Apple, Provider::Immich] {
        let core = core(provider, ScanAccess::Full);
        let mut library = Library::new(provider);
        let long = "長い説明".repeat(1_000);
        library.facts.caption = Some(long.clone());
        let page = AssetMetadataEntry {
            key: library.asset.key.clone(),
            metadata: library.facts.clone().paged(),
        };
        core.catalog
            .write(|tx| tx.put_metadata(&[page]))
            .map_err(|e| format!("{e:?}"))?;
        assert_eq!(stored(&core, &library)?.caption_truncated, Some(true));
        let change = || {
            let text = "短い説明".to_owned();
            match provider {
                Provider::Apple => MetadataEdit::Caption { text },
                _ => MetadataEdit::Description { text },
            }
        };
        edit(&core, &mut library, change())?;
        assert!(core.view().error.is_some());
        assert!(library.writes.is_empty() && record(&core, EDIT).is_err());

        let keys = vec![library.asset.key.clone()];
        drive(&core, &mut library, Event::ReadMetadata { keys })?;
        assert_eq!(core.view().error, None);
        assert_eq!(library.writes, [] as [String; 0]);
        let read = stored(&core, &library)?;
        assert_eq!(read.caption.as_ref(), Some(&long));
        assert_eq!(read.caption_truncated, None);

        edit(&core, &mut library, change())?;
        assert_eq!(core.view().error, None);
        assert_eq!(library.facts.caption.as_deref(), Some("短い説明"));
        undo(&core, &mut library)?;
        assert_eq!(core.view().error, None);
        assert_eq!(library.facts.caption, Some(long));
    }
    Ok(())
}

#[test]
fn a_key_that_may_not_attach_tags_leaves_no_trace_and_no_lock() -> Result<(), String> {
    let core = core(Provider::Immich, ScanAccess::Full);
    let mut library = Library::new(Provider::Immich);
    library.permissions = vec!["asset.read", "asset.update", "tag.create"];
    edit(&core, &mut library, keywords(&["海"], &["山"]))?;
    assert!(core.view().error.is_some());
    assert_eq!(library.sent, [] as [String; 0]);
    assert_eq!(record(&core, EDIT)?.outcome, MetadataOutcome::NotApplied);
    let event = Event::EditMetadata {
        keys: vec![library.asset.key.clone()],
        edit: MetadataEdit::Rating { stars: 5 },
        id: UNDO.into(),
    };
    drive(&core, &mut library, event)?;
    assert_eq!(core.view().error, None);
    assert_eq!(library.facts.rating, Some(5));
    Ok(())
}

#[test]
fn a_lost_answer_to_a_tag_write_stays_unknown() -> Result<(), String> {
    let core = core(Provider::Immich, ScanAccess::Full);
    let mut library = Library::new(Provider::Immich);
    library.lose_attachment = true;
    edit(&core, &mut library, keywords(&["海"], &[]))?;
    assert!(core.view().error.is_some());
    assert_eq!(
        record(&core, EDIT)?.outcome,
        MetadataOutcome::SubmittedUnknown
    );
    Ok(())
}
