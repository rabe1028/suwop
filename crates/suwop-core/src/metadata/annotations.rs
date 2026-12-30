//! Ratings, keywords and captions that a provider keeps with a photo.
use super::{MetadataEdit, MetadataOutcome, MetadataRecord, MetadataValues};
use crate::domain::AssetKey;
use std::collections::BTreeSet;

const TEXT_BYTES: usize = 65_536;
const KEYWORD_BYTES: usize = 256;
const MOST_KEYWORDS: usize = 64;

pub(super) fn text(text: &str, name: &str) -> Result<(), String> {
    if text.len() > TEXT_BYTES || text.contains('\0') {
        return Err(format!(
            "{name}は{TEXT_BYTES}バイト以内で、NULを含めず入力してください。"
        ));
    }
    Ok(())
}

pub(super) fn stars(stars: u8) -> Result<u8, String> {
    if stars > 5 {
        return Err("評価は 0〜5 で指定してください。".into());
    }
    Ok(stars)
}

pub(super) fn keywords(
    add: &[String],
    remove: &[String],
) -> Result<(Vec<String>, Vec<String>), String> {
    if add.len() + remove.len() > MOST_KEYWORDS {
        return Err(format!(
            "一度に変更できるキーワードは{MOST_KEYWORDS}件までです。"
        ));
    }
    let added = add
        .iter()
        .map(|word| keyword(word))
        .collect::<Result<BTreeSet<_>, _>>()?;
    let removed: BTreeSet<_> = remove.iter().cloned().collect();
    if removed
        .iter()
        .any(|word| added.iter().any(|other| same_word(word, other)))
    {
        return Err("同じキーワードを同時に追加・削除できません。".into());
    }
    Ok((added.into_iter().collect(), removed.into_iter().collect()))
}

fn keyword(word: &str) -> Result<String, String> {
    let word = word.trim();
    if word.is_empty() || word.len() > KEYWORD_BYTES || word.chars().any(char::is_control) {
        return Err(format!(
            "キーワードは1行で、{KEYWORD_BYTES}バイト以内で入力してください。"
        ));
    }
    Ok(word.into())
}

/// A provider may attach a word it already knows in another case.
fn same_word(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// Only the named words count. Other words may have changed at the provider meanwhile.
pub(super) fn keywords_applied(add: &[String], remove: &[String], actual: &[String]) -> bool {
    add.iter()
        .all(|word| actual.iter().any(|other| same_word(word, other)))
        && !remove.iter().any(|word| actual.contains(word))
}

/// Takes back what the recorded edits did to their own words, and nothing else.
pub(super) fn restored_keywords(
    edits: &[&MetadataEdit],
    before: &MetadataValues,
    after: &MetadataValues,
) -> Result<MetadataEdit, String> {
    let (Some(before), Some(after)) = (&before.keywords, &after.keywords) else {
        return Err("元のキーワードが不明なため復元できません。".into());
    };
    let mut add = BTreeSet::new();
    let mut remove = BTreeSet::new();
    for edit in edits {
        let MetadataEdit::Keywords {
            add: added,
            remove: removed,
        } = edit
        else {
            continue;
        };
        remove.extend(
            after
                .iter()
                .filter(|word| !before.contains(word))
                .filter(|word| added.iter().any(|other| same_word(word, other.trim())))
                .cloned(),
        );
        add.extend(
            removed
                .iter()
                .filter(|word| before.contains(word) && !after.contains(word))
                .cloned(),
        );
    }
    Ok(MetadataEdit::Keywords {
        add: add.into_iter().collect(),
        remove: remove.into_iter().collect(),
    })
}

/// The edits of one photo that a restore has to take back.
pub(super) fn keyword_edits<'a>(
    records: &'a [MetadataRecord],
    record: &'a MetadataRecord,
    key: &AssetKey,
    original: bool,
) -> Vec<&'a MetadataEdit> {
    records
        .iter()
        .chain(std::iter::once(record))
        .filter(|item| {
            item.id == record.id
                || original
                    && item.keys == record.keys
                    && item.outcome == MetadataOutcome::VerifiedApplied
        })
        .filter_map(|item| {
            let index = item.keys.iter().position(|other| other == key)?;
            item.member_edits.get(index)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| (*word).to_owned()).collect()
    }
    fn values(keywords: &[&str]) -> MetadataValues {
        MetadataValues {
            keywords: Some(words(keywords)),
            ..Default::default()
        }
    }
    fn edit(add: &[&str], remove: &[&str]) -> MetadataEdit {
        MetadataEdit::Keywords {
            add: words(add),
            remove: words(remove),
        }
    }
    fn restored(
        edits: &[&MetadataEdit],
        before: &[&str],
        after: &[&str],
    ) -> Result<(Vec<String>, Vec<String>), String> {
        match restored_keywords(edits, &values(before), &values(after))? {
            MetadataEdit::Keywords { add, remove } => Ok((add, remove)),
            _ => Err("another kind of edit".into()),
        }
    }

    #[test]
    fn only_the_named_words_decide_whether_an_edit_was_applied() -> Result<(), String> {
        let edit = edit(&["海"], &["山"]);
        assert!(edit.matches(&values(&["海", "外部で追加"]))?);
        assert!(edit.matches(&values(&["海"]))?);
        assert!(!edit.matches(&values(&["海", "山"]))?);
        assert!(!edit.matches(&values(&["外部で追加"]))?);
        assert!(!edit.matches(&MetadataValues::default())?);
        Ok(())
    }

    #[test]
    fn undo_touches_only_the_words_of_the_edit() -> Result<(), String> {
        let first = edit(&["海", "旅行"], &["山"]);
        let undone = restored(&[&first], &["旅行", "山", "空"], &["海", "旅行", "川"])?;
        assert_eq!(undone, (words(&["山"]), words(&["海"])));
        let second = edit(&["山"], &["海"]);
        let original = restored(&[&first, &second], &["山"], &["旅行", "山"])?;
        assert_eq!(original, (words(&[]), words(&["旅行"])));
        Ok(())
    }

    #[test]
    fn undo_removes_the_spelling_that_the_provider_stored() -> Result<(), String> {
        let added = edit(&["beach"], &[]);
        assert!(added.matches(&values(&["Beach"]))?);
        let undone = restored(&[&added], &[], &["Beach"])?;
        assert_eq!(undone, (words(&[]), words(&["Beach"])));
        Ok(())
    }

    #[test]
    fn impossible_annotations_are_rejected() {
        for word in ["", "  ", "a\nb", &"語".repeat(100)] {
            assert!(edit(&[word], &[]).change().is_err());
        }
        assert!(edit(&["海"], &["海"]).change().is_err());
        assert!(
            MetadataEdit::Keywords {
                add: vec!["a".into(); 65],
                remove: vec![]
            }
            .change()
            .is_err()
        );
        assert!(MetadataEdit::Rating { stars: 6 }.change().is_err());
        assert!(
            MetadataEdit::Caption { text: "\0".into() }
                .change()
                .is_err()
        );
        assert!(MetadataEdit::Rating { stars: 0 }.change().is_ok());
    }
}
