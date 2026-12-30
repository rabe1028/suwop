use crate::{ReadTx, Result, ScopeFlags, facts::TextField, materialize::Photo, model::Provider};
use rusqlite::types::Value;
use std::fmt::Write;

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Term {
    pub text: Option<String>,
    /// Also looks at printed text, scene words and the camera.
    pub contents: bool,
    /// Numbers at either end of a text are complete, so "1月" is not a part of "11月".
    pub whole_numbers: bool,
    /// Inclusive local days such as `20250701..=20250731`.
    pub days: Vec<(i32, i32)>,
    /// Inclusive month-days of any year such as `701..=731`.
    pub yearly: Vec<(i32, i32)>,
    pub flags: i64,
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
        for (from, to) in &self.days {
            any.push(format!("local_day BETWEEN {from} AND {to}"));
        }
        for (from, to) in &self.yearly {
            any.push(format!("local_day%10000 BETWEEN {from} AND {to}"));
        }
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

    pub(crate) fn has_text(&self) -> bool {
        self.text.is_some()
    }

    fn is_in(&self, text: &str) -> bool {
        self.text.as_ref().is_some_and(|word| {
            text.match_indices(word.as_str()).any(|(at, found)| {
                let continues = |inside: Option<char>, outside: Option<char>| {
                    self.whole_numbers
                        && [inside, outside]
                            .into_iter()
                            .all(|end| end.is_some_and(|end| end.is_ascii_digit()))
                };
                !continues(found.chars().next(), text[..at].chars().next_back())
                    && !continues(
                        found.chars().next_back(),
                        text[at + found.len()..].chars().next(),
                    )
            })
        })
    }

    fn matches(&self, photo: &Photo, columns: &Columns<'_>) -> bool {
        let day = photo.day.and_then(|day| i32::try_from(day).ok());
        let within = |ranges: &[(i32, i32)], day: i32| {
            ranges.iter().any(|(from, to)| (*from..=*to).contains(&day))
        };
        self.is_in(&photo.text)
            || self.contents && photo.contents.as_ref().is_some_and(|text| self.is_in(text))
            || photo.flags & self.flags != 0
            || self.provider.is_some_and(|provider| {
                photo.mask.cast_unsigned() & columns.scopes.providers[provider as usize] != 0
            })
            || day.is_some_and(|day| within(&self.days, day) || within(&self.yearly, day % 10000))
    }
}

pub(crate) const FIELDS: usize = TextField::Camera as usize + 1;

/// Which fields of one photo hold one of these words.
pub(crate) fn fields_with(words: &[&Term], text: &str, contents: &str) -> [bool; FIELDS] {
    let mut found = [false; FIELDS];
    let lines = text.lines().map(|line| (line, false));
    for (line, printed) in lines.chain(contents.lines().map(|line| (line, true))) {
        let mark = line.bytes().next().map_or(0, usize::from);
        let field = if mark < FIELDS { mark } else { 0 };
        found[field] |= words
            .iter()
            .any(|word| (word.contents || !printed) && word.is_in(line));
    }
    found
}

/// The text ends with a line break and is compared after a space, so both ends have a neighbor.
fn whole_number_pattern(word: &str) -> String {
    let neighbor = |end: Option<char>| match end {
        Some(end) if end.is_ascii_digit() => "[^0-9]",
        _ => "",
    };
    let mut pattern = format!("*{}", neighbor(word.chars().next()));
    for character in word.chars() {
        match character {
            '*' | '?' | '[' => {
                let _ = write!(pattern, "[{character}]");
            }
            _ => pattern.push(character),
        }
    }
    pattern.push_str(neighbor(word.chars().next_back()));
    pattern.push('*');
    pattern
}

/// The ways to meet one term, with the cheapest first. `texts` names the texts of the photo.
pub(crate) fn alternatives(
    term: &Term,
    columns: &Columns<'_>,
    texts: &str,
    args: &mut Vec<Value>,
) -> Vec<String> {
    let mut any = term.photo_alternatives(columns);
    if let Some(word) = &term.text {
        let named = |column: &str| {
            if columns.open {
                format!("{texts}{column}")
            } else {
                format!("coalesce({texts}ungated_{column},{texts}{column})")
            }
        };
        let text = named("text");
        args.push(Value::Text(word.clone()));
        if term.whole_numbers {
            any.push(format!("iif(instr({text},?)>0,(' '||{text}) GLOB ?,0)"));
            args.push(Value::Text(whole_number_pattern(word)));
        } else {
            any.push(format!("instr({text},?)>0"));
        }
        if term.contents {
            any.push(format!("instr({},?)>0", named("contents")));
            args.push(Value::Text(word.clone()));
        }
    }
    if any.is_empty() {
        any.push("0".into());
    }
    any
}

/// Photo columns come first: rows they accept or reject never load their text.
pub(crate) fn predicate(terms: &[Term], columns: &Columns<'_>, args: &mut Vec<Value>) -> String {
    let mut photo = String::new();
    let mut texts = String::new();
    for term in terms {
        let clauses = if term.has_text() {
            &mut texts
        } else {
            &mut photo
        };
        let any = alternatives(term, columns, "", args).join(" OR ");
        let _ = write!(clauses, " AND ({any})");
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
