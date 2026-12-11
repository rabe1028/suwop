use super::{
    Command, Context, Event, Model, ShellOperation,
    live::{ImmichLockedLivePending, ImmichLockedLiveTicket},
    video::{ImmichLockedVideoAcquisitionLease, ImmichLockedVideoPending, ImmichLockedVideoTicket},
};
use crate::app::{Effect, io};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(
    tag = "type",
    content = "data",
    rename_all = "camelCase",
    deny_unknown_fields
)]
pub enum LockedMediaInspection {
    Video {
        pending: ImmichLockedVideoPending,
    },
    Live {
        pending: ImmichLockedLivePending,
        #[serde(rename = "quoteDeadlineUnixMilliseconds")]
        quote_deadline_unix_milliseconds: u64,
        #[serde(rename = "remainingMilliseconds")]
        remaining_milliseconds: u64,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(
    tag = "type",
    content = "data",
    rename_all = "camelCase",
    deny_unknown_fields
)]
pub enum LockedMediaTicket {
    Video(Box<ImmichLockedVideoTicket>),
    Live(Box<ImmichLockedLiveTicket>),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(
    tag = "type",
    content = "data",
    rename_all = "camelCase",
    deny_unknown_fields
)]
pub enum LockedMediaPending {
    Video(ImmichLockedVideoPending),
    Live(ImmichLockedLivePending),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(
    tag = "type",
    content = "data",
    rename_all = "camelCase",
    deny_unknown_fields
)]
pub enum LockedMediaQuiescence {
    Video {
        pending: Option<ImmichLockedVideoPending>,
    },
    Live {
        pending: Option<ImmichLockedLivePending>,
    },
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum LockedMediaKind {
    Video,
    Live,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum ExtensionError {
    Shortened,
    Overflow,
}

pub(super) fn rounded_successor(
    previous: Instant,
    bound: Instant,
) -> Result<(Instant, u64), ExtensionError> {
    let extension = bound
        .checked_duration_since(previous)
        .ok_or(ExtensionError::Shortened)?;
    let milliseconds =
        u64::try_from(extension.as_millis()).map_err(|_| ExtensionError::Overflow)?;
    let deadline = previous
        .checked_add(Duration::from_millis(milliseconds))
        .ok_or(ExtensionError::Overflow)?;
    Ok((deadline, milliseconds))
}

pub(super) fn schedule(
    pending: LockedMediaPending,
    lease: ImmichLockedVideoAcquisitionLease,
) -> Command<Effect, Event> {
    Command::new(move |ctx| async move {
        let _: Result<serde_json::Value, _> = io(
            &ctx,
            ShellOperation::ScheduleImmichLockedMediaAcquisitionExpiry { pending, lease },
        )
        .await;
    })
}

pub(super) fn renew<Receipt: serde::de::DeserializeOwned>(
    schedule: Command<Effect, Event>,
    ticket: LockedMediaTicket,
    previous_lease_id: u64,
    lease: ImmichLockedVideoAcquisitionLease,
    complete: impl FnOnce(Result<Receipt, String>) -> Event + Send + 'static,
) -> Command<Effect, Event> {
    schedule.and(Command::new(move |ctx: Context| async move {
        let result = io(
            &ctx,
            ShellOperation::RenewImmichLockedMediaAcquisition {
                ticket,
                previous_lease_id,
                lease,
            },
        )
        .await;
        ctx.send_event(complete(result));
    }))
}

pub(super) fn quiesce<Pending>(
    model: &mut Model,
    pending: Option<Pending>,
    has_retired_owner: bool,
    stop: impl FnOnce(&mut Model) -> Command<Effect, Event>,
) -> (Option<Pending>, Command<Effect, Event>) {
    let cleanup = if pending.is_some() || has_retired_owner {
        stop(model)
    } else {
        Command::done()
    };
    (pending, cleanup)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renewal_uses_whole_milliseconds_relative_to_the_previous_deadline() {
        let now = Instant::now();
        let previous = now + Duration::from_millis(1);
        assert_eq!(
            rounded_successor(previous, previous + Duration::from_micros(1_999)),
            Ok((previous + Duration::from_millis(1), 1))
        );
        assert_eq!(
            rounded_successor(previous, previous + Duration::from_micros(999)),
            Ok((previous, 0))
        );
        assert_eq!(
            rounded_successor(previous, now),
            Err(ExtensionError::Shortened)
        );
    }
}
