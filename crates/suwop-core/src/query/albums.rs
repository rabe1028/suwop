use super::{
    AlbumKey, AlbumPermissions, BrowserOptions, Grouping, PhotoTile, PreviewRef, ReadTx, Result,
    SessionSnapshot, bounded, gallery, masks,
};
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct Albums {
    pub key: Option<AlbumKey>,
    pub after: Option<AlbumCursor>,
    pub limit: u32,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AlbumCursor {
    pub scope: i64,
    pub ordinal: i64,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AlbumSummary {
    pub cursor: AlbumCursor,
    pub key: AlbumKey,
    pub title: String,
    pub permissions: AlbumPermissions,
    pub visible_count: u32,
    pub full_access: bool,
    pub cover: Option<PreviewRef>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(
    tag = "type",
    content = "data",
    deny_unknown_fields,
    rename_all = "camelCase"
)]
pub enum WindowSource {
    Gallery,
    Album(AlbumKey),
    AlbumCandidates(AlbumKey),
}
use suwop_catalog::browse::{AlbumAccess, AlbumRow, AlbumWindow};

pub(super) fn access(tx: &ReadTx<'_>, s: &SessionSnapshot) -> Result<AlbumAccess> {
    let (current, full) = masks(tx, s)?;
    let (albums, editable) = tx.access_masks(&s.albums)?;
    Ok(AlbumAccess {
        readable: current & albums,
        editable,
        full: full & editable,
    })
}

pub(super) fn key(row: &AlbumRow) -> AlbumKey {
    AlbumKey {
        provider: row.provider,
        scope: row.name.clone(),
        album_id: row.native.clone(),
    }
}
pub(super) fn resolve(
    tx: &ReadTx<'_>,
    source: Option<&WindowSource>,
    s: &SessionSnapshot,
) -> Result<Option<AlbumWindow>> {
    let Some(WindowSource::Album(k) | WindowSource::AlbumCandidates(k)) = source else {
        return Ok(None);
    };
    let Some(row) = tx
        .albums_page(
            s.apple_ok,
            access(tx, s)?,
            (0, 0),
            1,
            Some((k.provider, &k.scope, &k.album_id)),
            None,
        )?
        .pop()
    else {
        return Ok(Some(AlbumWindow::Empty));
    };
    Ok(Some(if !row.readable {
        AlbumWindow::Empty
    } else if matches!(source, Some(WindowSource::Album(_))) {
        AlbumWindow::Members(row.id)
    } else if row.full && serde_json::from_str::<AlbumPermissions>(&row.permissions)?.add {
        AlbumWindow::Candidates {
            album: row.id,
            scope: row.scope,
        }
    } else {
        AlbumWindow::Empty
    }))
}
impl Albums {
    pub fn read(
        &self,
        tx: &ReadTx<'_>,
        s: &SessionSnapshot,
        _seq: u64,
    ) -> Result<Vec<AlbumSummary>> {
        bounded(self.limit, 200)?;
        let after = self.after.as_ref().map_or((0, 0), |v| (v.scope, v.ordinal));
        let rows = tx.albums_page(
            s.apple_ok,
            access(tx, s)?,
            after,
            self.limit,
            self.key
                .as_ref()
                .map(|k| (k.provider, k.scope.as_str(), k.album_id.as_str())),
            None,
        )?;
        summaries(tx, s, rows)
    }
}

fn summaries(
    tx: &ReadTx<'_>,
    s: &SessionSnapshot,
    rows: Vec<AlbumRow>,
) -> Result<Vec<AlbumSummary>> {
    let b = gallery::browse(tx, s, &BrowserOptions::default(), Grouping::All)?;
    rows.into_iter()
        .map(|row| {
            let (visible_count, id) = if row.readable {
                tx.album_stats(row.id)?
            } else {
                (0, None)
            };
            let cover = b
                .tiles(id.as_slice())?
                .pop()
                .map(|t| PhotoTile::from(t).preview);
            Ok(AlbumSummary {
                cursor: AlbumCursor {
                    scope: row.scope,
                    ordinal: row.ordinal,
                },
                key: key(&row),
                title: row.title,
                permissions: if row.editable {
                    serde_json::from_str(&row.permissions)?
                } else {
                    AlbumPermissions::default()
                },
                visible_count,
                full_access: row.full,
                cover,
            })
        })
        .collect()
}

pub(super) fn titled(
    tx: &ReadTx<'_>,
    s: &SessionSnapshot,
    limit: u32,
    matches: impl Fn(&str) -> bool,
) -> Result<Vec<AlbumSummary>> {
    const PAGE: u32 = 200;
    let access = access(tx, s)?;
    let mut found = vec![];
    let mut after = (0, 0);
    loop {
        let page = tx.albums_page(s.apple_ok, access, after, PAGE, None, None)?;
        let complete = page.len() < PAGE as usize;
        if let Some(last) = page.last() {
            after = (last.scope, last.ordinal);
        }
        found.extend(
            page.into_iter()
                .filter(|row| row.readable && matches(&row.title)),
        );
        if complete || found.len() >= limit as usize {
            found.truncate(limit as usize);
            return summaries(tx, s, found);
        }
    }
}
