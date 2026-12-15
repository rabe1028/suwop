use super::OrdinaryAdmission;
use std::collections::BTreeSet;

macro_rules! choices {
    ($(#[$attr:meta])* $vis:vis enum $name:ident { $($variant:ident),+ $(,)? }) => {
        $(#[$attr])*
        $vis enum $name { $($variant),+ }

        #[cfg(test)]
        impl $name {
            const ALL: &[Self] = &[$(Self::$variant),+];
        }
    };
}

choices! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
    pub enum PersistenceUncertainty {
        Receipt,
        ProtectionMembership,
        ImmichVisibility,
        ImmichArchive,
        ImmichLivePlacement,
    }
}

choices! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub(crate) enum Gate {
        AppleScanProgress,
        BeforeProtectionMutation,
        LibraryWorkflow,
        LibraryAllowedWhileUncertain,
        ProtectionMutation,
        ProtectionRecovery,
        ArchiveMutation,
        ArchiveInspect,
        ArchiveRecovery,
        VisibilityMutation,
        VisibilityInspect,
        VisibilityRecovery,
        LockedMembership,
        LockedMedia,
        LockedLiveMetadata,
        LivePlacementPrepare,
        LivePlacementRecovery,
        OrdinaryLiveProof,
        LiveResources,
        OrdinarySelected,
        PeopleDiscovery,
    }
}

impl Gate {
    pub(super) fn library_workflow(admission: OrdinaryAdmission) -> Self {
        match admission {
            OrdinaryAdmission::AllowedWhileUncertain => Self::LibraryAllowedWhileUncertain,
            OrdinaryAdmission::RequiresConfirmedMembership
            | OrdinaryAdmission::RequiresConfirmedVisibilityBeforeProtection => {
                Self::LibraryWorkflow
            }
        }
    }
}

#[derive(Debug, Default)]
pub struct WriteGate(BTreeSet<PersistenceUncertainty>);

impl WriteGate {
    pub(super) fn set(&mut self, reason: PersistenceUncertainty, uncertain: bool) {
        if uncertain {
            self.0.insert(reason);
        } else {
            self.0.remove(&reason);
        }
    }

    pub(crate) fn is_uncertain(&self, reason: PersistenceUncertainty) -> bool {
        self.0.contains(&reason)
    }

    pub(crate) fn blocks(&self, gate: Gate) -> bool {
        use PersistenceUncertainty::{
            ImmichArchive, ImmichLivePlacement, ImmichVisibility, ProtectionMembership,
        };
        let exempt: &[_] = match gate {
            Gate::AppleScanProgress
            | Gate::LibraryWorkflow
            | Gate::ArchiveMutation
            | Gate::ArchiveInspect
            | Gate::VisibilityMutation
            | Gate::LiveResources
            | Gate::OrdinarySelected
            | Gate::PeopleDiscovery => &[ImmichArchive, ImmichLivePlacement],
            Gate::BeforeProtectionMutation | Gate::VisibilityInspect | Gate::LockedMedia => {
                &[ProtectionMembership, ImmichArchive, ImmichLivePlacement]
            }
            Gate::ProtectionMutation | Gate::LockedMembership => {
                &[ImmichVisibility, ImmichArchive, ImmichLivePlacement]
            }
            Gate::ProtectionRecovery | Gate::ArchiveRecovery => &[
                ProtectionMembership,
                ImmichVisibility,
                ImmichArchive,
                ImmichLivePlacement,
            ],
            Gate::VisibilityRecovery => {
                &[ProtectionMembership, ImmichVisibility, ImmichLivePlacement]
            }
            Gate::LockedLiveMetadata | Gate::LivePlacementPrepare | Gate::LivePlacementRecovery => {
                &[ProtectionMembership, ImmichArchive]
            }
            Gate::OrdinaryLiveProof => &[ImmichArchive],
            Gate::LibraryAllowedWhileUncertain => return false,
        };
        self.0.iter().any(|reason| !exempt.contains(reason))
    }
}

#[cfg(test)]
mod tests {
    use super::{super::Model, Gate, PersistenceUncertainty, WriteGate};

    #[test]
    fn every_gate_refuses_outstanding_uncertainty_except_its_documented_exemptions()
    -> Result<(), String> {
        use Gate::*;
        use PersistenceUncertainty::{
            ImmichArchive as A, ImmichLivePlacement as L, ImmichVisibility as V,
            ProtectionMembership as M,
        };

        let expected: &[(Gate, &[PersistenceUncertainty])] = &[
            (AppleScanProgress, &[A, L]),
            (BeforeProtectionMutation, &[M, A, L]),
            (LibraryWorkflow, &[A, L]),
            (LibraryAllowedWhileUncertain, PersistenceUncertainty::ALL),
            (ProtectionMutation, &[V, A, L]),
            (ProtectionRecovery, &[M, V, A, L]),
            (ArchiveMutation, &[A, L]),
            (ArchiveInspect, &[A, L]),
            (ArchiveRecovery, &[M, V, A, L]),
            (VisibilityMutation, &[A, L]),
            (VisibilityInspect, &[M, A, L]),
            (VisibilityRecovery, &[M, V, L]),
            (LockedMembership, &[V, A, L]),
            (LockedMedia, &[M, A, L]),
            (LockedLiveMetadata, &[M, A]),
            (LivePlacementPrepare, &[M, A]),
            (LivePlacementRecovery, &[M, A]),
            (OrdinaryLiveProof, &[A]),
            (LiveResources, &[A, L]),
            (OrdinarySelected, &[A, L]),
            (PeopleDiscovery, &[A, L]),
        ];
        assert_eq!(Gate::ALL.len(), expected.len());
        for &gate in Gate::ALL {
            let admitted = expected
                .iter()
                .find_map(|&(policy, flags)| (gate == policy).then_some(flags))
                .ok_or_else(|| format!("missing expectations for {gate:?}"))?;
            assert!(!WriteGate::default().blocks(gate), "{gate:?}");
            for &reason in PersistenceUncertainty::ALL {
                let mut model = Model::default();
                model.set_persistence_uncertain(reason, true);
                assert_eq!(
                    model.write_gate().blocks(gate),
                    !admitted.contains(&reason),
                    "{gate:?} with {reason:?}"
                );
            }
        }
        Ok(())
    }

    #[test]
    fn recovering_one_flow_does_not_unblock_another_uncertain_flow() {
        use PersistenceUncertainty::{ImmichVisibility, ProtectionMembership};
        let mut model = Model::default();
        model.set_persistence_uncertain(ProtectionMembership, true);
        model.set_persistence_uncertain(ImmichVisibility, true);
        model.set_persistence_uncertain(ProtectionMembership, false);
        assert!(model.write_gate().blocks(Gate::LibraryWorkflow));
        assert!(!model.write_gate().is_uncertain(ProtectionMembership));
        model.set_persistence_uncertain(ImmichVisibility, false);
        assert!(!model.write_gate().blocks(Gate::LibraryWorkflow));
    }
}
