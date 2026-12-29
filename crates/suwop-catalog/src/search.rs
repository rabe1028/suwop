use crate::{ReadTx, Result, ScopeFlags, materialize::Photo, model::Provider};
use rusqlite::types::Value;
use std::fmt::Write;

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Term {
    pub text: Option<String>,
    pub flags: u8,
    pub provider: Option<Provider>,
    pub albums: Vec<i64>,
}

const ALBUM_PHOTOS: &str = "SELECT a.photo_id FROM album_member m JOIN album b ON b.id=m.album_id
     JOIN asset a ON a.scope_id=b.scope_id AND a.native_id=m.native_id
     WHERE a.photo_id IS NOT NULL AND m.album_id IN";

pub(crate) struct Columns<'a> {
    pub(crate) open: bool,
    pub(crate) scopes: &'a ScopeFlags,
}

impl Columns<'_> {
    fn provider_mask(&self, provider: Provider) -> i64 {
        if !self.open && provider == Provider::Apple {
            0
        } else {
            self.scopes.providers[provider as usize].cast_signed()
        }
    }
}

fn ids(albums: &[i64]) -> String {
    albums
        .iter()
        .map(i64::to_string)
        .collect::<Vec<_>>()
        .join(",")
}

impl Term {
    fn photo_alternatives(&self, columns: &Columns<'_>) -> Vec<String> {
        let mut any = vec![];
        if self.flags != 0 {
            let field = if columns.open {
                "flags"
            } else {
                "ungated_flags"
            };
            any.push(format!("({field}&{})<>0", self.flags));
        }
        if let Some(provider) = self.provider {
            any.push(format!(
                "(scope_mask&{})<>0",
                columns.provider_mask(provider)
            ));
        }
        if !self.albums.is_empty() {
            any.push(format!(
                "photo.id IN ({ALBUM_PHOTOS} ({}))",
                ids(&self.albums)
            ));
        }
        any
    }

    fn is_in(&self, text: &str) -> bool {
        self.text.as_ref().is_some_and(|word| text.contains(word))
    }

    fn matches(&self, photo: &Photo, columns: &Columns<'_>) -> bool {
        self.is_in(&photo.text)
            || photo.flags & i64::from(self.flags) != 0
            || self.provider.is_some_and(|provider| {
                photo.mask.cast_unsigned() & columns.scopes.providers[provider as usize] != 0
            })
    }
}

/// Photo columns come first: rows they accept or reject never load their text.
pub(crate) fn predicate(terms: &[Term], columns: &Columns<'_>, args: &mut Vec<Value>) -> String {
    let mut photo = String::new();
    let mut texts = String::new();
    let text = if columns.open {
        "text"
    } else {
        "coalesce(ungated_text,text)"
    };
    for term in terms {
        let mut any = term.photo_alternatives(columns);
        let Some(word) = &term.text else {
            let clause = if any.is_empty() {
                "0".to_owned()
            } else {
                any.join(" OR ")
            };
            let _ = write!(photo, " AND ({clause})");
            continue;
        };
        any.push(format!("instr({text},?)>0"));
        args.push(Value::Text(word.clone()));
        let _ = write!(texts, " AND ({})", any.join(" OR "));
    }
    if !texts.is_empty() {
        let _ = write!(
            photo,
            " AND EXISTS(SELECT 1 FROM photo_text WHERE photo_id=photo.id{texts})"
        );
    }
    photo
}

impl ReadTx<'_> {
    pub(crate) fn matches_terms(
        &self,
        id: i64,
        photo: &Photo,
        terms: &[Term],
        columns: &Columns<'_>,
    ) -> Result<bool> {
        for term in terms {
            if !term.matches(photo, columns)
                && (term.albums.is_empty() || !self.in_albums(id, &term.albums)?)
            {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn in_albums(&self, id: i64, albums: &[i64]) -> Result<bool> {
        Ok(self
            .db
            .prepare_cached(&format!(
                "SELECT EXISTS(SELECT 1 FROM asset a JOIN album_member m ON m.native_id=a.native_id
                 JOIN album b ON b.id=m.album_id AND b.scope_id=a.scope_id
                 WHERE a.photo_id=?1 AND m.album_id IN ({}))",
                ids(albums)
            ))?
            .query_row([id], |row| row.get(0))?)
    }

    pub fn album_titles(&self, open: bool, readable: u64) -> Result<Vec<(i64, String)>> {
        Ok(self
            .db
            .prepare_cached(
                "SELECT b.id,b.title FROM album b JOIN scope s ON s.id=b.scope_id
                 JOIN album_scope t ON t.scope_id=s.id
                 WHERE (?1 OR s.provider<>0) AND t.access IN (0,1) AND (?2 & (1<<s.bit))<>0
                 ORDER BY b.scope_id,b.ordinal",
            )?
            .query_map(rusqlite::params![open, readable.cast_signed()], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })?
            .collect::<rusqlite::Result<_>>()?)
    }
}
