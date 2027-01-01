use super::{Provider, Runtime};
use crate::{
    app::ConnectionSettings,
    connections::{ConnectionName, ImmichConnection},
    editing::EditClipboard,
};
use suwop_repository::{ReadTx, StoreError, stage::RowRev};

#[derive(Debug, Clone, Default)]
pub(crate) struct Roster {
    pub apple_scope: String,
    pub connection: Option<ConnectionSettings>,
    pub immich_connections: Vec<ImmichConnection>,
    pub amazon_connection: Option<crate::amazon::Connection>,
    pub amazon_connections: Vec<crate::amazon::Connection>,
    pub connection_names: Vec<ConnectionName>,
    pub edit_clipboard: Option<EditClipboard>,
    pub clipboard_rev: Option<RowRev>,
    revision: Option<RowRev>,
}
impl Roster {
    #[cfg(test)]
    pub(super) fn fixture() -> Self {
        Self {
            apple_scope: "apple".into(),
            ..Self::default()
        }
    }
    pub(crate) fn read(tx: &ReadTx<'_>) -> Result<Self, StoreError> {
        let rows = tx.connections::<Self>()?;
        let clipboard = tx.kv::<EditClipboard>("edit.clipboard")?;
        Ok(Self {
            apple_scope: tx.kv::<String>("apple.scope")?.map_or_default(|r| r.value),
            connection: rows.connection,
            immich_connections: rows.immich_connections,
            amazon_connection: rows.amazon_connection,
            amazon_connections: rows.amazon_connections,
            connection_names: rows.connection_names,
            clipboard_rev: clipboard.as_ref().map(|r| r.rev),
            edit_clipboard: clipboard.map(|r| r.value),
            revision: tx.kv::<()>("connection.revision")?.map(|r| r.rev),
        })
    }
}
impl Runtime<'_> {
    pub(super) fn load_roster(&mut self) -> Result<(), String> {
        self.roster = self
            .catalog
            .read(Roster::read)
            .map_err(|_| crate::journal_store::ERROR)?;
        self.access.acknowledge(&self.roster);
        Ok(())
    }
    pub(super) fn save_roster(&mut self) -> Result<(), String> {
        self.save_accounts(None)
    }
    pub(super) fn save_accounts(&mut self, prune: Option<Provider>) -> Result<(), String> {
        let rows = &self.roster;
        let result = self
            .catalog
            .write(|tx| {
                let rev = tx.put_kv("connection.revision", &(), self.roster.revision)?;
                for header in tx.read().scope_headers()? {
                    if Some(header.provider) != prune {
                        continue;
                    }
                    let keep = match header.provider {
                        Provider::Immich => rows
                            .immich_connections
                            .iter()
                            .any(|r| r.scope == header.name),
                        Provider::Amazon => rows
                            .amazon_connections
                            .iter()
                            .any(|r| r.scope == header.name),
                        Provider::Apple => true,
                    };
                    if !keep {
                        super::auto_copy::forget(tx, header.provider, &header.name)?;
                        tx.forget_inventory(header.provider, &header.name)?;
                    }
                }
                for account in &rows.immich_connections {
                    tx.scope(Provider::Immich, &account.scope)?;
                }
                for account in &rows.amazon_connections {
                    tx.scope(Provider::Amazon, &account.scope)?;
                }
                tx.put_connections(rows)?;
                Ok(rev)
            })
            .map_err(|e| crate::journal_store::failure(&self.access, e))?;
        self.roster.revision = Some(result.value);
        self.access.acknowledge(&self.roster);
        if self
            .access
            .verified_trash()
            .is_some_and(|scope| self.active_immich_scope().ok().flatten() != Some(scope))
        {
            self.access.set_verified_trash(None);
        }
        Ok(())
    }
}
