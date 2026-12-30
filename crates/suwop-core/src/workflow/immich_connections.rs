//! Connection identities are authenticated once before any account-scoped I/O.
use super::{Runtime, bind_ordinary_context};
use crate::{
    app::{ConnectionSettings, ShellOperation, io},
    connections::{ImmichConnection, same_settings},
    domain::Provider,
    immich::{Session, connect},
};
use serde_json::Value;
use std::collections::BTreeSet;

#[cfg(test)]
mod tests;

impl Runtime<'_> {
    pub(super) fn active_immich_scope(&self) -> Result<Option<String>, String> {
        let Some(settings) = &self.roster.connection else {
            return Ok(None);
        };
        let mut matching = self
            .roster
            .immich_connections
            .iter()
            .filter(|c| same_settings(&c.settings, settings));
        let first = matching.next();
        if matching.next().is_some() {
            return Err("Immich 接続のアカウントが重複しています。".into());
        }
        Ok(first.map(|entry| entry.scope.clone()))
    }

    async fn connect_immich_settings(
        &self,
        settings: &ConnectionSettings,
        expected_scope: Option<&str>,
    ) -> Result<Session, String> {
        let key: String = io(
            self.ctx,
            ShellOperation::ReadCredential {
                account: settings.credential_id.clone(),
            },
        )
        .await?;
        let mut session = connect(self.ctx, &settings.address, &key, settings.allow_http).await?;
        self.check_ordinary_generation()?;
        if expected_scope.is_some_and(|scope| scope != session.scope) {
            return Err(
                "保存時と Immich のアカウントが異なります。接続設定で明示的に再接続してください。"
                    .into(),
            );
        }
        self.bind_immich_session(&mut session);
        Ok(session)
    }

    fn bind_immich_session(&self, session: &mut Session) {
        bind_ordinary_context(
            session,
            &self.ordinary_generation,
            self.started_ordinary_generation,
            &self.ordinary_revision,
        );
    }

    pub(super) async fn immich_session_for_scope(&self, scope: &str) -> Result<Session, String> {
        if let Some(session) = &self.session
            && session.scope == scope
            && self
                .active_immich_scope()?
                .as_deref()
                .is_none_or(|active| active == scope)
        {
            return Ok(session.clone());
        }
        let connection = self
            .roster
            .immich_connections
            .iter()
            .find(|c| c.scope == scope)
            .ok_or("この Immich アカウントに再接続してください。")?;
        self.connect_immich_settings(&connection.settings, Some(scope))
            .await
    }

    pub(super) fn session(&self) -> Result<&Session, String> {
        self.session
            .as_ref()
            .ok_or_else(|| "Immich に接続してください。".into())
    }

    pub(super) async fn ensure_session(&mut self) -> Result<(), String> {
        let expected = self.active_immich_scope()?;
        if let Some(session) = &self.session {
            if expected
                .as_ref()
                .is_some_and(|scope| scope != &session.scope)
            {
                return Err("保存時と Immich のアカウントが異なります。".into());
            }
            return Ok(());
        }
        let Some(settings) = self.roster.connection.clone() else {
            return Ok(());
        };
        let session = self
            .connect_immich_settings(&settings, expected.as_deref())
            .await?;
        self.session = Some(session);
        Ok(())
    }

    fn forget_immich_connection(&mut self, scope: &str) {
        self.roster.immich_connections.retain(|c| c.scope != scope);
        self.roster
            .connection_names
            .retain(|entry| entry.key.provider != Provider::Immich || entry.key.scope != scope);
    }

    pub(super) fn invalidate_immich_scope(&mut self, scope: &str) {
        self.access.invalidate_scope(Provider::Immich, scope);
    }

    pub(super) async fn remove_unused_immich_credential(&self, account: String) {
        if self
            .roster
            .connection
            .as_ref()
            .is_some_and(|s| s.credential_id == account)
            || self
                .roster
                .immich_connections
                .iter()
                .any(|c| c.settings.credential_id == account)
        {
            return;
        }
        let _: Result<Value, _> = io(self.ctx, ShellOperation::RemoveCredential { account }).await;
    }

    fn immich_credential_in_use(&self, credential_id: &str) -> bool {
        self.roster
            .connection
            .as_ref()
            .is_some_and(|c| c.credential_id == credential_id)
            || self
                .roster
                .immich_connections
                .iter()
                .any(|c| c.settings.credential_id == credential_id)
    }

    pub(super) async fn add_immich_credential(
        &mut self,
        settings: ConnectionSettings,
        key: String,
        now: f64,
    ) -> Result<String, String> {
        if key.trim().is_empty() || self.immich_credential_in_use(&settings.credential_id) {
            return Err("新しい接続のAPIキーを確認してください。".into());
        }
        let _: Value = io(
            self.ctx,
            ShellOperation::SaveCredential {
                account: settings.credential_id.clone(),
                key: key.trim().into(),
            },
        )
        .await?;
        self.add_immich_connection(settings, now).await
    }

    async fn add_immich_connection(
        &mut self,
        mut settings: ConnectionSettings,
        now: f64,
    ) -> Result<String, String> {
        let session = match self.connect_immich_settings(&settings, None).await {
            Ok(session) => session,
            Err(error) => {
                self.remove_unused_immich_credential(settings.credential_id)
                    .await;
                return Err(error);
            }
        };
        settings.address.clone_from(&session.endpoint);
        let old = self.roster.clone();
        let replaced = self
            .roster
            .immich_connections
            .iter()
            .find(|c| c.scope == session.scope)
            .cloned();
        let active = self.roster.connection.is_none()
            || self.active_immich_scope()?.as_deref() == Some(&session.scope);
        self.roster
            .immich_connections
            .retain(|c| c.scope != session.scope);
        self.roster.immich_connections.push(ImmichConnection {
            scope: session.scope.clone(),
            settings: settings.clone(),
            version: session.version.clone(),
        });
        if active {
            self.roster.connection = Some(settings);
        }
        self.invalidate_immich_scope(&session.scope);
        if let Err(error) = self.save_roster() {
            self.roster = old;
            // A failed callback can follow a successful durable save. Keep both
            // credential references until the saved settings can be read again.
            return Err(error);
        }
        self.access
            .revoke_albums(Some(Provider::Immich), Some(&session.scope));
        self.progress("接続を保存しました。");
        if let Some(previous) = replaced {
            self.remove_unused_immich_credential(previous.settings.credential_id)
                .await;
        }
        if active {
            self.session = Some(session);
        }
        self.refresh(false, now).await?;
        Ok("Immich の接続先を追加しました。".into())
    }

    pub(super) async fn activate_immich_connection(
        &mut self,
        scope: &str,
    ) -> Result<String, String> {
        let session = self.immich_session_for_scope(scope).await?;
        let settings = self
            .roster
            .immich_connections
            .iter()
            .find(|c| c.scope == scope)
            .ok_or("接続先がありません。")?
            .settings
            .clone();
        self.roster.connection = Some(settings);
        self.save_roster()?;
        self.access.set_verified_trash(None);
        self.session = Some(session);
        Ok("Immich の接続先を選択しました。".into())
    }

    pub(super) async fn disconnect_immich_connection(
        &mut self,
        scope: &str,
    ) -> Result<String, String> {
        let removed: Vec<_> = self
            .roster
            .immich_connections
            .iter()
            .filter(|c| c.scope == scope)
            .map(|c| c.settings.credential_id.clone())
            .collect();
        if removed.is_empty() {
            return Err("接続先がありません。".into());
        }
        let old = self.roster.clone();
        let selected = self.active_immich_scope()?.as_deref() == Some(scope);
        self.forget_immich_connection(scope);
        if selected {
            self.roster.connection = None;
        }
        if let Err(error) = self.save_accounts(Some(crate::domain::Provider::Immich)) {
            self.roster = old;
            return Err(error);
        }
        self.access
            .revoke_albums(Some(Provider::Immich), Some(scope));
        if selected {
            self.session = None;
        }
        for account in removed {
            self.remove_unused_immich_credential(account).await;
        }
        Ok("接続を解除しました。転送履歴は保持しています。".into())
    }

    pub(super) async fn disconnect(&mut self) -> Result<String, String> {
        if let Some(scope) = self.active_immich_scope()? {
            return self.disconnect_immich_connection(&scope).await;
        }
        let old = self.roster.clone();
        let previous = self.roster.connection.take();
        if let Err(error) = self.save_accounts(Some(crate::domain::Provider::Immich)) {
            self.roster = old;
            return Err(error);
        }
        self.session = None;
        if let Some(settings) = previous {
            self.remove_unused_immich_credential(settings.credential_id)
                .await;
        }
        Ok("接続を解除しました。転送履歴は保持しています。".into())
    }

    /// Configure is an explicit replacement of the selected connection.
    pub(super) async fn configure(
        &mut self,
        address: &str,
        key: &str,
        allow_http: bool,
        id: String,
        now: f64,
    ) -> Result<String, String> {
        if self.immich_credential_in_use(&id) {
            return Err("再接続には新しい認証情報 ID を使用してください。".into());
        }
        let mut session = connect(self.ctx, address, key.trim(), allow_http).await?;
        self.check_ordinary_generation()?;
        self.bind_immich_session(&mut session);
        let active = self.active_immich_scope()?;
        if active.as_deref() != Some(session.scope.as_str())
            && self
                .roster
                .immich_connections
                .iter()
                .any(|c| c.scope == session.scope)
        {
            return Err(
                "この Immich アカウントは登録済みです。切り替えるか、再接続してください。".into(),
            );
        }
        let settings = ConnectionSettings {
            address: session.endpoint.clone(),
            allow_http,
            credential_id: id.clone(),
        };
        let _: Value = io(
            self.ctx,
            ShellOperation::SaveCredential {
                account: id,
                key: key.trim().into(),
            },
        )
        .await?;
        let old = self.roster.clone();
        let mut replaced = vec![session.scope.clone()];
        if let Some(scope) = active {
            replaced.push(scope);
        }
        let mut removed = BTreeSet::new();
        for scope in &replaced {
            removed.extend(
                self.roster
                    .immich_connections
                    .iter()
                    .filter(|c| c.scope == *scope)
                    .map(|c| c.settings.credential_id.clone()),
            );
            self.forget_immich_connection(scope);
        }
        self.roster.immich_connections.push(ImmichConnection {
            scope: session.scope.clone(),
            settings: settings.clone(),
            version: session.version.clone(),
        });
        self.roster.connection = Some(settings);
        if let Err(error) = self.save_accounts(Some(crate::domain::Provider::Immich)) {
            self.roster = old;
            // Do not strand a connection whose save committed before a lost reply.
            return Err(error);
        }
        for scope in replaced {
            self.access
                .revoke_albums(Some(Provider::Immich), Some(&scope));
        }
        self.progress("接続を保存しました。");
        removed.extend(old.connection.map(|previous| previous.credential_id));
        for account in removed {
            self.remove_unused_immich_credential(account).await;
        }
        self.session = Some(session);
        self.refresh(false, now).await?;
        Ok("Immich に接続しました。".into())
    }
}
