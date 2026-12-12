use crate::{
    app::Inspection,
    domain::{AssetKey, Provider, ScanAccess},
};
use std::collections::{BTreeMap, BTreeSet};

/// Immutable evidence from a specific library projection, not current read/write authority.
#[derive(Debug, Default)]
pub struct PresentationRevision {
    content: String,
    displayed: BTreeSet<AssetKey>,
    operations: BTreeSet<AssetKey>,
    read_only: BTreeSet<AssetKey>,
    selected_generation: u64,
    pair_proofs: Vec<(String, u64)>,
    preview_sources: BTreeMap<String, AssetKey>,
    preview_scan: bool,
    access: Vec<(Provider, String, ScanAccess)>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
#[allow(clippy::struct_excessive_bools)]
pub struct PresentationInvalidations {
    pub protected_content: bool,
    pub ordinary_content: bool,
    pub thumbnails: bool,
    pub redact_error: bool,
}

impl From<&Inspection> for PresentationRevision {
    fn from(view: &Inspection) -> Self {
        Self {
            content: view.private_content_revision.clone(),
            displayed: view
                .photos
                .iter()
                .flat_map(|p| p.assets.iter().map(|a| a.key.clone()))
                .collect(),
            operations: view.ordinary_content_keys.iter().cloned().collect(),
            read_only: view
                .ordinary_selected_presentation
                .iter()
                .map(|p| p.key.clone())
                .chain(
                    view.ordinary_live_pairs
                        .iter()
                        .map(|p| p.parent_key.clone()),
                )
                .collect(),
            selected_generation: view.ordinary_selected_generation,
            pair_proofs: view
                .ordinary_live_pairs
                .iter()
                .map(|p| (p.proof_id.clone(), p.generation))
                .collect(),
            preview_sources: view.preview_sources.clone(),
            preview_scan: view.apple_scan_preview,
            access: view
                .state
                .snapshots
                .iter()
                .map(|s| (s.provider, s.scope.clone(), s.access))
                .collect(),
        }
    }
}

impl PresentationRevision {
    #[must_use]
    pub fn invalidations(&self, previous: Option<&Self>) -> PresentationInvalidations {
        let Some(previous) = previous else {
            return PresentationInvalidations {
                thumbnails: true,
                ..PresentationInvalidations::default()
            };
        };
        let protected_content = previous.content != self.content;
        let mut removed = previous.displayed.difference(&self.displayed);
        let lost_display = removed.clone().next().is_some();
        let ordinary_content = lost_display
            && (protected_content
                || previous.selected_generation != self.selected_generation
                || removed.any(|key| {
                    !previous.read_only.contains(key) || previous.operations.contains(key)
                }));
        let replaced_source = previous
            .preview_sources
            .iter()
            .any(|(id, key)| self.preview_sources.get(id) != Some(key));
        let lost_pair = previous
            .pair_proofs
            .iter()
            .any(|proof| !self.pair_proofs.contains(proof));
        let reduced_access = previous.access.iter().any(|(provider, scope, access)| {
            *access != ScanAccess::Unavailable
                && !self.access.iter().any(|(next_provider, next_scope, next)| {
                    provider == next_provider
                        && scope == next_scope
                        && (*next == ScanAccess::Full
                            || (*access == ScanAccess::Limited && *next == ScanAccess::Limited))
                })
        });
        PresentationInvalidations {
            protected_content,
            ordinary_content,
            thumbnails: protected_content
                || lost_display
                || replaced_source
                || previous.pair_proofs != self.pair_proofs,
            redact_error: lost_display
                || !previous.operations.is_subset(&self.operations)
                || (replaced_source && !previous.preview_scan && !self.preview_scan)
                || lost_pair
                || reduced_access,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(asset_id: &str) -> AssetKey {
        AssetKey {
            provider: Provider::Immich,
            scope: "scope".into(),
            asset_id: asset_id.into(),
        }
    }

    #[test]
    fn isolated_read_only_loss_refreshes_thumbnails_and_redacts_without_cancelling_operations() {
        let previous = PresentationRevision {
            displayed: [key("selected"), key("paired"), key("ordinary")].into(),
            read_only: [key("selected"), key("paired")].into(),
            operations: [key("ordinary")].into(),
            ..PresentationRevision::default()
        };
        let mut next = PresentationRevision {
            displayed: [key("ordinary")].into(),
            operations: [key("ordinary")].into(),
            ..PresentationRevision::default()
        };
        assert_eq!(
            next.invalidations(Some(&previous)),
            PresentationInvalidations {
                thumbnails: true,
                redact_error: true,
                ..PresentationInvalidations::default()
            }
        );
        next.selected_generation += 1;
        assert!(next.invalidations(Some(&previous)).ordinary_content);
        next.selected_generation = previous.selected_generation;
        next.content = "changed".into();
        let changes = next.invalidations(Some(&previous));
        assert!(changes.protected_content);
        assert!(changes.ordinary_content);
        assert!(changes.thumbnails);
    }

    #[test]
    fn a_removed_operation_key_is_not_isolated_even_if_it_also_had_read_only_proof() {
        for read_only in [BTreeSet::new(), [key("removed")].into()] {
            let previous = PresentationRevision {
                displayed: [key("removed")].into(),
                operations: [key("removed")].into(),
                read_only,
                ..PresentationRevision::default()
            };
            let changes = PresentationRevision::default().invalidations(Some(&previous));
            assert!(changes.ordinary_content);
            assert!(changes.thumbnails);
            assert!(changes.redact_error);
        }
    }

    #[test]
    fn losing_an_unproven_display_key_cancels_ordinary_presentations() {
        let previous = PresentationRevision {
            displayed: [key("shown")].into(),
            ..PresentationRevision::default()
        };
        let next = PresentationRevision::default();
        assert!(next.invalidations(Some(&previous)).ordinary_content);
    }

    #[test]
    fn content_revision_without_display_loss_revokes_only_protected_presentations() {
        let previous = PresentationRevision::default();
        let next = PresentationRevision {
            content: "changed".into(),
            ..PresentationRevision::default()
        };
        assert_eq!(
            next.invalidations(Some(&previous)),
            PresentationInvalidations {
                protected_content: true,
                thumbnails: true,
                ..PresentationInvalidations::default()
            }
        );
    }

    #[test]
    fn operation_loss_in_a_retained_row_only_redacts_the_error() {
        let previous = PresentationRevision {
            displayed: [key("retained")].into(),
            operations: [key("retained")].into(),
            ..PresentationRevision::default()
        };
        let next = PresentationRevision {
            displayed: [key("retained")].into(),
            ..PresentationRevision::default()
        };
        assert_eq!(
            next.invalidations(Some(&previous)),
            PresentationInvalidations {
                redact_error: true,
                ..PresentationInvalidations::default()
            }
        );
    }

    #[test]
    fn preview_additions_do_not_invalidate_but_replacements_or_removal_refresh_thumbnails() {
        let mut previous = PresentationRevision::default();
        let mut next = PresentationRevision {
            preview_sources: [("row".into(), key("first"))].into(),
            ..PresentationRevision::default()
        };
        assert_eq!(
            next.invalidations(None),
            PresentationInvalidations {
                thumbnails: true,
                ..PresentationInvalidations::default()
            }
        );
        assert_eq!(
            next.invalidations(Some(&previous)),
            PresentationInvalidations::default()
        );
        std::mem::swap(&mut previous, &mut next);
        for replacement in [None, Some(key("second"))] {
            next.preview_sources = replacement
                .into_iter()
                .map(|key| ("row".into(), key))
                .collect();
            for (before_scan, after_scan) in [(false, false), (true, false), (false, true)] {
                previous.preview_scan = before_scan;
                next.preview_scan = after_scan;
                assert_eq!(
                    next.invalidations(Some(&previous)),
                    PresentationInvalidations {
                        thumbnails: true,
                        redact_error: !before_scan && !after_scan,
                        ..PresentationInvalidations::default()
                    }
                );
            }
        }
    }

    #[test]
    fn changing_pair_proofs_refreshes_thumbnails_but_only_losing_proof_redacts_errors() {
        let mut previous = PresentationRevision::default();
        let mut next = PresentationRevision {
            pair_proofs: vec![("proof".into(), 1)],
            ..PresentationRevision::default()
        };
        assert_eq!(
            next.invalidations(Some(&previous)),
            PresentationInvalidations {
                thumbnails: true,
                ..PresentationInvalidations::default()
            }
        );
        std::mem::swap(&mut previous, &mut next);
        for pair_proofs in [vec![], vec![("proof".into(), 2)], vec![("other".into(), 1)]] {
            next.pair_proofs = pair_proofs;
            assert_eq!(
                next.invalidations(Some(&previous)),
                PresentationInvalidations {
                    thumbnails: true,
                    redact_error: true,
                    ..PresentationInvalidations::default()
                }
            );
        }
    }

    #[test]
    fn catalog_access_reduction_redacts_the_error_without_requiring_visible_rows() {
        use ScanAccess::{Full, Limited, Unavailable};
        for (before, after, redacted) in [
            (Full, Some(Limited), true),
            (Full, Some(Unavailable), true),
            (Limited, None, true),
            (Limited, Some(Limited), false),
            (Limited, Some(Full), false),
            (Unavailable, None, false),
        ] {
            let previous = PresentationRevision {
                access: vec![(Provider::Apple, "scope".into(), before)],
                ..PresentationRevision::default()
            };
            let next = PresentationRevision {
                access: after
                    .into_iter()
                    .map(|access| (Provider::Apple, "scope".into(), access))
                    .collect(),
                ..PresentationRevision::default()
            };
            assert_eq!(
                next.invalidations(Some(&previous)),
                PresentationInvalidations {
                    redact_error: redacted,
                    ..PresentationInvalidations::default()
                }
            );
        }
    }
}
