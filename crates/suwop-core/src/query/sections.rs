use super::{
    Cursor, DateSection, DateSections, GalleryLayout, Grouping, LibraryCounts, PhotoPosition,
    PositionOf, Result, SectionPage, StoreError, WindowLayout, WindowSource, gallery::browse,
};
use crate::session::SessionSnapshot;
use suwop_repository::{ReadTx, browse::Seek};

impl Grouping {
    pub(super) fn divisor(self) -> i32 {
        match self {
            Self::All => 0,
            Self::Days => 1,
            Self::Months => 100,
            Self::Years => 10000,
        }
    }
    pub(super) fn key(self, day: Option<i32>) -> Option<i32> {
        day.and_then(|d| d.checked_div(self.divisor()))
    }
}
impl From<[u32; 5]> for LibraryCounts {
    fn from([total, favorites, videos, live, raw]: [u32; 5]) -> Self {
        Self {
            total,
            favorites,
            videos,
            live,
            raw,
        }
    }
}
impl GalleryLayout {
    pub fn read(
        &self,
        tx: &ReadTx<'_>,
        session: &SessionSnapshot,
        seq: u64,
    ) -> Result<WindowLayout> {
        let b = browse(tx, session, &self.spec, self.grouping)?;
        let counts = LibraryCounts::from(b.counts()?);
        let total = if b.whole_timeline() {
            Some(counts.total)
        } else {
            b.flat_total()?
        };
        if let Some(total) = total {
            return Ok(WindowLayout {
                seq,
                total,
                sections: u32::from(total != 0),
                counts,
            });
        }
        let mut layout = WindowLayout {
            seq,
            total: 0,
            sections: 0,
            counts,
        };
        let mut previous = None;
        b.visit(None, true, |day, _| {
            let key = self.grouping.key(day);
            if previous != Some(key) {
                layout.sections += 1;
                previous = Some(key);
            }
            layout.total += 1;
            true
        })?;
        Ok(layout)
    }
}
impl DateSections {
    /// First viewport only. The unfiltered timeline already knows its
    /// population, and photos for an album are counted without their order.
    /// Defer the O(N) walk for distant seeks until a later page or viewer
    /// return actually needs a second anchor.
    pub fn opening(
        &self,
        tx: &ReadTx<'_>,
        session: &SessionSnapshot,
        seq: u64,
    ) -> Result<SectionPage> {
        if !(1..=256).contains(&self.limit) || self.after.is_some() {
            return Err(StoreError::Invalid);
        }
        let b = browse(tx, session, &self.spec, self.grouping)?;
        let count = if b.whole_timeline() {
            Some(b.counts()?[0])
        } else if matches!(self.spec.source, Some(WindowSource::AlbumCandidates(_))) {
            b.flat_total()?
        } else {
            None
        };
        let Some(count) = count else {
            return self.read(tx, session, seq);
        };
        let mut sections = vec![];
        b.visit(None, true, |_, start| {
            sections.push(DateSection {
                key: None,
                count,
                start: start.into(),
                anchors: vec![],
            });
            false
        })?;
        if sections.is_empty() != (count == 0) {
            return Err(StoreError::Storage);
        }
        Ok(SectionPage {
            seq,
            sections,
            next: None,
        })
    }

    pub fn read(
        &self,
        tx: &ReadTx<'_>,
        session: &SessionSnapshot,
        seq: u64,
    ) -> Result<SectionPage> {
        if !(1..=256).contains(&self.limit) {
            return Err(StoreError::Invalid);
        }
        let b = browse(tx, session, &self.spec, self.grouping)?;
        if self.after.is_none() && b.whole_timeline() {
            let (count, anchors) = b.timeline_anchors()?;
            let mut cursors = anchors.into_iter().map(Cursor::from);
            let sections = cursors
                .next()
                .map(|start| DateSection {
                    key: None,
                    count,
                    start,
                    anchors: cursors.collect(),
                })
                .into_iter()
                .collect();
            return Ok(SectionPage {
                seq,
                sections,
                next: None,
            });
        }
        let mut sections: Vec<DateSection> = vec![];
        let mut previous = None;
        let mut next = None;
        b.visit(
            self.after.as_ref().map(Seek::from).as_ref(),
            false,
            |day, s| {
                let key = self.grouping.key(day);
                if let Some(section) = sections.last_mut().filter(|a| a.key == key) {
                    if section.count.is_multiple_of(4096) {
                        section.anchors.push(s.clone().into());
                    }
                    section.count += 1;
                } else {
                    if sections.len() == self.limit as usize {
                        next = previous.take();
                        return false;
                    }
                    sections.push(DateSection {
                        key,
                        start: s.clone().into(),
                        count: 1,
                        anchors: vec![],
                    });
                }
                previous = Some(Cursor::from(s));
                true
            },
        )?;
        Ok(SectionPage {
            seq,
            sections,
            next,
        })
    }
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SectionHint {
    pub seq: u64,
    pub key: Option<i32>,
}

impl PositionOf {
    /// Seek directly to the viewer cursor before choosing section-local anchors.
    pub fn section(
        &self,
        tx: &ReadTx<'_>,
        session: &SessionSnapshot,
        seq: u64,
    ) -> Result<SectionHint> {
        let b = browse(tx, session, &self.spec, self.grouping)?;
        let mut hint = None;
        b.visit(Some(&Seek::from(&self.cursor)), true, |day, s| {
            if s.id == self.cursor.id && s.ordinal == self.cursor.ordinal {
                hint = Some(SectionHint {
                    seq,
                    key: self.grouping.key(day),
                });
            }
            false
        })?;
        hint.ok_or(StoreError::Stale)
    }

    pub fn read(
        &self,
        tx: &ReadTx<'_>,
        session: &SessionSnapshot,
        seq: u64,
    ) -> Result<PhotoPosition> {
        let b = browse(tx, session, &self.spec, self.grouping)?;
        let mut index = 0;
        let mut previous = None;
        let mut answer = None;
        // A closed Apple gate redacts sort names. IDs alone do not preserve name order.
        let offset = if matches!(self.spec.sort, crate::browser::PhotoSort::Name)
            && self.cursor.name.is_none()
        {
            0
        } else {
            self.anchors.partition_point(|a| self.before(a))
        };
        let anchor = offset.checked_sub(1).map(|i| Seek::from(&self.anchors[i]));
        if anchor.is_some() {
            index = u32::try_from(offset - 1).map_err(|_| StoreError::Invalid)? * 4096;
        }
        b.visit(anchor.as_ref(), true, |day, s| {
            let section = self.grouping.key(day);
            if previous.is_some_and(|p| p != section) {
                index = 0;
            }
            previous = Some(section);
            if s.id == self.cursor.id && s.ordinal == self.cursor.ordinal {
                answer = Some(PhotoPosition {
                    seq,
                    section,
                    index,
                });
                return false;
            }
            index += 1;
            true
        })?;
        answer.ok_or(StoreError::Stale)
    }
    fn before(&self, a: &Cursor) -> bool {
        use crate::browser::PhotoSort;
        let b = &self.cursor;
        let sort = match super::conditions::album_newest_first(&self.spec) {
            Some(true) => PhotoSort::Newest,
            Some(false) => PhotoSort::Oldest,
            None if matches!(self.spec.source, Some(super::WindowSource::Album(_))) => {
                return a.ordinal <= b.ordinal;
            }
            None => self.spec.sort,
        };
        match sort {
            PhotoSort::Name => (&a.name, a.id) <= (&b.name, b.id),
            PhotoSort::Newest | PhotoSort::AddedNewest => (a.instant, a.id) >= (b.instant, b.id),
            PhotoSort::Oldest | PhotoSort::AddedOldest => {
                (a.instant.is_none(), a.instant, a.id) <= (b.instant.is_none(), b.instant, b.id)
            }
        }
    }
}
