use super::{
    BrowserOptions, Catalog, Cursor, Grouping, ReadTx, Result, SessionSnapshot, StoreError,
    WindowDelta, gallery,
};
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SelectionSummary {}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SelectionCounts {
    pub photos: u32,
    pub assets: u32,
    pub actions: Vec<SelectionAction>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum SelectionAction {
    Clear,
    Share,
    ShareCurrent,
    Transfer,
    Favorite,
    PasteEdits,
    HideApple,
    TrashBoth,
    TrashApple,
    TrashImmich,
}
impl SelectionSummary {
    pub fn read(&self, tx: &ReadTx<'_>, s: &SessionSnapshot, _seq: u64) -> Result<SelectionCounts> {
        let (photos, assets) = tx.selection_counts(s.apple_ok)?;
        let mut actions = vec![];
        if photos > 0 {
            actions.push(SelectionAction::Clear);
            if s.ready && !s.busy && !s.gate.library_blocked {
                use crate::domain::Provider;
                actions.extend([
                    SelectionAction::Share,
                    SelectionAction::Transfer,
                    SelectionAction::Favorite,
                ]);
                if assets <= 500 {
                    actions.push(SelectionAction::ShareCurrent);
                }
                let providers = tx.selected_providers(s.apple_ok)?;
                if providers.contains(&Provider::Apple) {
                    if tx
                        .kv::<crate::editing::EditClipboard>("edit.clipboard")?
                        .is_some()
                    {
                        actions.push(SelectionAction::PasteEdits);
                    }
                    actions.extend([SelectionAction::HideApple, SelectionAction::TrashApple]);
                }
                if providers.contains(&Provider::Immich) {
                    actions.push(SelectionAction::TrashImmich);
                    if providers.contains(&Provider::Apple)
                        && !providers.contains(&Provider::Amazon)
                    {
                        actions.push(SelectionAction::TrashBoth);
                    }
                }
            }
        }
        Ok(SelectionCounts {
            photos,
            assets,
            actions,
        })
    }
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum SelectionWrite {
    Select {
        ids: Vec<i64>,
        selected: bool,
    },
    ClearSelection,
    KeepShown {
        spec: BrowserOptions,
    },
    SelectAll {
        spec: BrowserOptions,
        seq: u64,
    },
    SelectRange {
        spec: BrowserOptions,
        seq: u64,
        from: Cursor,
        to: Cursor,
    },
}
impl SelectionWrite {
    pub fn apply(
        &self,
        catalog: &Catalog,
        s: &SessionSnapshot,
    ) -> std::result::Result<suwop_repository::Committed<()>, suwop_repository::CommitError> {
        catalog.write(|tx| match self {
            Self::Select { ids, selected } => tx.select_photos(ids, *selected),
            Self::ClearSelection => tx.clear_selection(),
            Self::KeepShown { spec } => {
                tx.keep_selected_in(|read| gallery::browse(read, s, spec, Grouping::All))
            }
            Self::SelectAll { spec, seq } | Self::SelectRange { spec, seq, .. } => {
                let delta = WindowDelta {
                    spec: spec.clone(),
                    grouping: Grouping::All,
                    since: *seq,
                    visible: vec![],
                };
                let suwop_repository::Changes::Since(_, sets) =
                    catalog.changes_since(suwop_repository::ChangeSeq(*seq))
                else {
                    return Err(StoreError::Stale);
                };
                if delta.touches_layout(&sets) {
                    return Err(StoreError::Stale);
                }
                let range = if let Self::SelectRange { from, to, .. } = self {
                    Some((from.into(), to.into()))
                } else {
                    None
                };
                tx.select_window(
                    |read| gallery::browse(read, s, spec, Grouping::All),
                    range.as_ref().map(|(a, b)| (a, b)),
                )
            }
        })
    }
}
