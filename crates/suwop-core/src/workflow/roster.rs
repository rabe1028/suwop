use super::{Provider, Runtime, SavedLibrary};
use crate::{
    app::ConnectionSettings,
    connections::{ConnectionName, ImmichConnection},
    editing::EditClipboard,
};
use suwop_catalog::{ReadTx, StoreError, stage::RowRev};

#[derive(Default)]
pub(super) struct Roster {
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
    fn read(tx: &ReadTx<'_>) -> Result<Self, StoreError> {
        let rows = tx.connections::<SavedLibrary>()?;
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
    fn project(&self, s: &mut SavedLibrary) {
        s.apple_scope.clone_from(&self.apple_scope);
        s.connection.clone_from(&self.connection);
        s.immich_connections.clone_from(&self.immich_connections);
        s.amazon_connection.clone_from(&self.amazon_connection);
        s.amazon_connections.clone_from(&self.amazon_connections);
        s.connection_names.clone_from(&self.connection_names);
        s.edit_clipboard.clone_from(&self.edit_clipboard);
    }
}
impl Runtime<'_> {
    pub(super) fn load_roster(&mut self) -> Result<(), String> {
        self.roster = self
            .catalog
            .read(Roster::read)
            .map_err(|_| crate::journal_store::ERROR)?;
        self.roster.project(&mut self.state);
        Ok(())
    }
    pub(super) fn save_roster(&mut self) -> Result<(), String> {
        let mut rows = SavedLibrary::default();
        self.roster.project(&mut rows);
        let result = self
            .catalog
            .write(|tx| {
                let rev = tx.put_kv("connection.revision", &(), self.roster.revision)?;
                let old = tx.read().connections::<SavedLibrary>()?;
                for c in old.immich_connections {
                    if !rows.immich_connections.iter().any(|r| r.scope == c.scope) {
                        tx.forget_inventory(Provider::Immich, &c.scope)?;
                    }
                }
                for c in old.amazon_connections {
                    if !rows.amazon_connections.iter().any(|r| r.scope == c.scope) {
                        tx.forget_inventory(Provider::Amazon, &c.scope)?;
                    }
                }
                tx.put_connections(&rows)?;
                Ok(rev)
            })
            .map_err(|e| crate::journal_store::failure(&self.access, e))?;
        self.roster.revision = Some(result.value);
        self.roster.project(&mut self.state);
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
