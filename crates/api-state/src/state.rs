// Copyright (c) 2024 Ronan LE MEILLAT for SCTG Development
//
// This file is part of the SCTGDesk project.
//
// SCTGDesk is free software: you can redistribute it and/or modify
// it under the terms of the Affero General Public License version 3 as
// published by the Free Software Foundation.
//
// SCTGDesk is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// Affero General Public License for more details.
//
// You should have received a copy of the Affero General Public License
// along with SCTGDesk. If not, see <https://www.gnu.org/licenses/agpl-3.0.html>.
use crate::database::{DatabaseUserInfo, UserChangeError};
use crate::types;
use crate::{
    bearer::AuthenticatedUserInfo, database::Database, password::UserPasswordInfo, SessionId,
    UserId,
};
use std::{
    collections::HashMap,
    default::Default,
    path::Path,
    sync::atomic::{AtomicU64, Ordering},
    time::SystemTime,
};

use oauth2::ProviderConfig;

use tokio::sync::RwLock;
use utils::{
    AbPeer, AbRule, AbTag, AddUserRequest, AddressBook, CpuCount, Group, OidcState, Peer, Platform,
    Token, UpdateUserRequest, UserListResponse,
};

pub struct ApiState {
    last_maintenance_time: AtomicU64,
    access_tokens: RwLock<HashMap<Token, AccessTokenInfo>>,
    sessions: RwLock<SessionsState>,
    users: RwLock<HashMap<UserId, UserInfo>>,
    address_books: RwLock<HashMap<UserId, AddressBookInfo>>,
    oidc_sessions: RwLock<HashMap<String, OidcState>>,
    pub(crate) db: Database,
    pub(crate) oauth2_providers: RwLock<Vec<ProviderConfig>>,
}

impl ApiState {
    /// True when the database answers a trivial query (readiness probe).
    pub async fn is_ready(&self) -> bool {
        self.db.ping().await
    }

    /// Writes a consistent copy of the database to `path` (which must not exist).
    pub async fn backup_database_to(&self, path: &std::path::Path) -> Result<(), sqlx::Error> {
        self.db.backup_to(path).await
    }
}

#[derive(Debug, Clone)]
pub struct AccessTokenInfo {
    pub session_id: SessionId,
    pub user_id: UserId,
}

#[derive(Debug, Default)]
struct SessionsState {
    counter: SessionId,
    sessions: HashMap<SessionId, SessionInfo>,
}

/// What is kept in memory about a logged-in user. Not its name nor its rights: they are read from the database at
/// each request (see [`ApiState::find_session`]).
#[derive(Debug, Default)]
struct UserInfo {
    sessions_count: usize,
}

#[derive(Debug, Default)]
struct SessionInfo {
    #[allow(dead_code)]
    user_id: UserId,
}

#[derive(Debug, Clone)]
pub struct AddressBookInfo {
    modified: bool,
    remove_after_flush: bool,
    pub address_book: AddressBook,
}

const MAINTENANCE_INTERVAL_IN_SECS: u64 = 60;

fn secs_from_epoch() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

impl ApiState {
    pub async fn new_with_db<P: AsRef<Path>>(db_filename: P) -> Self {
        let db = Database::open(db_filename).await;
        db.purge_old_sessions().await;
        Self {
            last_maintenance_time: AtomicU64::new(0),
            access_tokens: Default::default(),
            sessions: Default::default(),
            users: Default::default(),
            address_books: Default::default(),
            db,
            oidc_sessions: Default::default(),
            oauth2_providers: Default::default(),
        }
    }

    pub async fn maintenance_flush_address_books(&self) {
        let mut state_address_books = self.address_books.write().await;

        let mut values: Vec<(UserId, AddressBook)> = vec![];

        for (user_id, address_book_info) in state_address_books.iter_mut() {
            if !address_book_info.modified {
                continue;
            }
            let user_id_clone = user_id.clone();
            values.push((user_id_clone, address_book_info.address_book.clone()));
            address_book_info.modified = false;
        }

        if !values.is_empty() {
            log::debug!("Need to update_address_books");
            self.db.update_legacy_address_books(values).await;
        }
    }

    pub async fn maintenance(&self) {
        self.maintenance_flush_address_books().await;
    }

    pub async fn check_maintenance(&self) {
        log::debug!("check_maintenance...");

        let now = secs_from_epoch();
        let last_mt = self.last_maintenance_time.load(Ordering::Relaxed);

        if now >= (last_mt + MAINTENANCE_INTERVAL_IN_SECS) {
            self.last_maintenance_time.store(now, Ordering::Relaxed);
            log::debug!("check_maintenance NOW");
            self.maintenance().await;
        }
    }

    pub async fn user_login<'s>(
        &self,
        username: &String,
        password_info: UserPasswordInfo<'s>,
        admin_only: bool,
    ) -> Option<(utils::UserInfo, Token)> {
        let (conn, user_id, email, db_user_info) =
            match self.db.find_user_by_name(username.as_str()).await {
                (conn, Some((user_id, email, db_user_info))) => {
                    (conn, user_id, email, db_user_info)
                }
                _ => return None,
            };
        if !db_user_info.active {
            return None;
        }

        if admin_only {
            if !db_user_info.admin {
                return None;
            }
        }

        let (conn, db_password_info) = match self
            .db
            .get_user_hashed_password(conn, user_id.clone())
            .await
        {
            (conn, Some(db_password_info)) => (conn, db_password_info),
            _ => return None,
        };

        if !password_info.check(db_password_info) {
            return None;
        }

        drop(conn);

        let access_token = self.get_access_token(user_id).await;

        Some((
            utils::UserInfo {
                name: username.to_string(),
                email,
                admin: db_user_info.admin,
                ..Default::default()
            },
            access_token,
        ))
    }

    async fn get_access_token(&self, user_id: Vec<u8>) -> Token {
        let access_token = Token::new_random();
        self.register_session(access_token, user_id.clone()).await;
        self.db.save_session(&access_token, &user_id).await;
        access_token
    }

    /// Adds a session to the state (a new login, or one restored from the database).
    async fn register_session(&self, access_token: Token, user_id: Vec<u8>) -> SessionId {
        let mut state_access_tokens = self.access_tokens.write().await;
        // two requests can restore the same session at once: the second one finds it
        if let Some(info) = state_access_tokens.get(&access_token) {
            return info.session_id;
        }
        let mut state_sessions = self.sessions.write().await;
        let mut state_users = self.users.write().await;

        state_sessions.counter += 1;
        let session_id = state_sessions.counter;

        if let Some(user_info) = state_users.get_mut(&user_id) {
            user_info.sessions_count += 1;
        } else {
            let user_info = UserInfo { sessions_count: 1 };
            state_users.insert(user_id.clone(), user_info);

            let mut state_address_books = self.address_books.write().await;
            if let Some(abi) = state_address_books.get_mut(&user_id) {
                abi.remove_after_flush = false;
            }
        }

        let session_info = SessionInfo {
            user_id: user_id.clone(),
        };

        let access_token_info = AccessTokenInfo {
            session_id,
            user_id,
        };

        let _ = state_sessions.sessions.insert(session_id, session_info);
        let _ = state_access_tokens.insert(access_token, access_token_info);
        session_id
    }

    /// Removes a session from the state; `None` if it is not there.
    async fn unregister_session(&self, access_token: &Token) -> Option<()> {
        let mut state_access_tokens = self.access_tokens.write().await;
        let mut state_sessions = self.sessions.write().await;
        let mut state_users = self.users.write().await;

        let info = state_access_tokens.remove(access_token)?;
        state_sessions.sessions.remove(&info.session_id);

        let user_info = state_users.get_mut(&info.user_id)?;
        user_info.sessions_count -= 1;
        if user_info.sessions_count == 0 {
            state_users.remove(&info.user_id);

            let mut state_address_books = self.address_books.write().await;
            if let Some(abi) = state_address_books.get_mut(&info.user_id) {
                abi.remove_after_flush = true;
            }
        }
        Some(())
    }

    /// The user of a session, `None` if the session ended or its user is disabled or deleted.
    ///
    /// The database is asked every time, and the name and the rights come from it: a user that is disabled, demoted
    /// or deleted must not keep its access until the server restarts. It also restores the sessions of before a
    /// restart, which the state does not know.
    pub async fn find_session(&self, access_token: &Token) -> Option<AuthenticatedUserInfo> {
        let Some((user_id, username, admin)) = self.db.find_session_user(access_token).await else {
            self.unregister_session(access_token).await;
            return None;
        };
        let session_id = self.register_session(*access_token, user_id.clone()).await;
        Some(AuthenticatedUserInfo {
            session_id,
            user_id,
            access_token: *access_token,
            username,
            admin,
        })
    }

    pub async fn get_user_address_book(&self, user_id: UserId) -> Option<AddressBook> {
        let state_address_books = self.address_books.read().await;

        let opt_ab = state_address_books
            .get(&user_id)
            .map(|abi| abi.address_book.clone());

        if opt_ab.is_some() {
            return opt_ab;
        }

        drop(state_address_books);

        let ab = self.db.get_legacy_address_book(user_id.clone()).await?;
        let abi = AddressBookInfo {
            modified: false,
            remove_after_flush: false,
            address_book: ab.clone(),
        };

        let mut state_address_books = self.address_books.write().await;
        state_address_books.insert(user_id, abi.clone());

        Some(ab)
    }

    pub async fn set_user_address_book(
        &self,
        user_id: UserId,
        address_book: AddressBook,
    ) -> Option<()> {
        log::debug!("set_user_ab()");
        let mut state_address_books = self.address_books.write().await;

        if let Some(abi) = state_address_books.get_mut(&user_id) {
            if abi.address_book != address_book {
                abi.modified = true;
                abi.address_book = address_book;
            };
        } else {
            let abi = AddressBookInfo {
                modified: false,
                remove_after_flush: false,
                address_book,
            };
            state_address_books.insert(user_id, abi);
        }
        // log::debug!("set_user_ab() 2");

        // let _ = self.db.update_ab( user_id, &abi.ab ).await;

        log::debug!("ab done!");
        Some(())
    }

    /// Ends the session of a request, in the state and in the database. `None` if it had already ended.
    pub async fn user_logout(&self, user: &AuthenticatedUserInfo) -> Option<()> {
        self.db.delete_session(&user.access_token).await;
        self.unregister_session(&user.access_token).await
    }

    pub async fn get_current_user_name(&self, user: &AuthenticatedUserInfo) -> Option<String> {
        Some(user.username.clone())
    }

    pub async fn is_current_user_admin(&self, user: &AuthenticatedUserInfo) -> Option<bool> {
        Some(user.admin)
    }

    pub async fn ui_get_all_users(&self) -> Option<Vec<types::UserInfo>> {
        self.db.ui_get_all_users().await
    }

    pub async fn ui_update_user_password(
        &self,
        username: String,
        old_password: String,
        new_password: String,
    ) -> Option<()> {
        self.db
            .update_user_password(username, old_password, new_password)
            .await
    }

    pub async fn ui_reset_user_password(
        &self,
        username: String,
        new_password: String,
    ) -> Option<()> {
        self.db.reset_user_password(username, new_password).await
    }

    pub async fn ui_create_user(
        &self,
        username: String,
        password: String,
        admin: bool,
    ) -> Option<UserId> {
        self.db.create_user(username, password, admin).await
    }

    /// Deletes a user, see [`UserChangeError`] for the reasons it may be kept.
    pub async fn user_delete(&self, user_id: &str) -> Result<(), UserChangeError> {
        let guid = self.db.delete_user(user_id).await?;
        // flushing the address book of a user that is gone would fail, and lose those flushed with it
        self.address_books.write().await.remove(&guid);
        Ok(())
    }

    pub async fn ui_get_user_info(&self, username: String) -> Option<types::UserInfo> {
        let res = self.db.ui_get_user_info(username).await;
        res
    }

    pub async fn update_systeminfo(&self, systeminfo: utils::SystemInfo) -> Option<()> {
        // must be written in the database immediately because peer is mainly used by hbbs
        self.db.update_systeminfo(systeminfo).await
    }

    pub async fn update_heartbeat(&self, heartbeat: utils::HeartbeatRequest) -> Option<()> {
        self.db.update_heartbeat(heartbeat).await
    }

    pub async fn get_oauth2_config(&self, config_file: &str) -> Option<Vec<ProviderConfig>> {
        let mut oauth2_providers = self.oauth2_providers.write().await;

        if oauth2_providers.is_empty() {
            log::debug!("get providers from {}", config_file);
            let config = oauth2::get_providers_config_from_file(config_file);
            if config.len() == 0 {
                return None;
            }
            for c in config.clone() {
                oauth2_providers.push(c);
            }
        }
        Some(oauth2_providers.clone())
    }

    pub async fn insert_oidc_session(
        &self,
        uuid_code: String,
        oidc_state: OidcState,
    ) -> Option<OidcState> {
        let mut oidc_sessions = self.oidc_sessions.write().await;
        let old_value = oidc_sessions.insert(uuid_code, oidc_state.clone());
        if old_value.is_none() {
            return Some(oidc_state);
        }
        None
    }

    pub async fn get_oidc_session(&self, uuid_code: String) -> Option<OidcState> {
        let oidc_sessions = self.oidc_sessions.read().await;
        oidc_sessions.get(&uuid_code).map(|s| s.clone())
    }

    /// Exchange code for tokens
    ///
    /// This function exchanges a code obtained from an oauth2 provider
    /// for an access token.
    /// If the oauth2 provider supports it, also an id token is exchanged.
    ///
    /// # Arguments
    ///
    /// * `authorization_code` - The code obtained from the oauth2 provider
    /// * `uuid_code` - The unique code to identify this code exchange request
    ///
    /// # Returns
    ///
    /// If the code exchange was successful, an `Option` containing the access
    /// and refresh tokens is returned, otherwise `None`.
    /// Whether the OIDC session `uuid_code` was started by the web console in redirect mode.
    pub async fn oidc_session_is_console(&self, uuid_code: &str) -> bool {
        self.oidc_sessions
            .read()
            .await
            .get(uuid_code)
            .map(|session| session.console)
            .unwrap_or(false)
    }

    pub async fn oidc_session_exchange_code(
        &self,
        authorization_code: String,
        uuid_code: String,
    ) -> Option<String> {
        let mut oidc_sessions = self.oidc_sessions.write().await;
        let oidc_session = oidc_sessions.get_mut(&uuid_code);
        if oidc_session.is_none() {
            return None;
        }
        let oidc_session = oidc_session.unwrap();
        oidc_session.code = Some(authorization_code.clone());
        if oidc_session.provider.is_some()
            && oidc_session.code.is_some()
            && oidc_session.callback_url.is_some()
        {
            let provider = oidc_session.clone().provider.unwrap();
            let callback_url = oidc_session.clone().callback_url.unwrap();
            let exchange_result = provider
                .exchange_code(authorization_code.as_str(), callback_url.as_str())
                .await;

            if exchange_result.is_ok() {
                let access_token = exchange_result.unwrap();
                let username = access_token.username.clone();

                oidc_session.auth_token = Some(access_token.access_token.clone());
                oidc_session.name = Some(if username.len() > 0 {
                    username.clone()
                } else {
                    oidc_session.id.clone()
                });
                oidc_session.verified_emails = access_token.verified_emails;
                log::debug!("oidc_session_exchange_code {:?}", oidc_session.auth_token);
                return Some(access_token.access_token);
            }
        }
        None
    }

    /// Check if the client uuid has completed the authorization flow
    /// If yes drop the session and provide the access token
    /// If not return None
    ///
    /// # Arguments
    ///
    /// * `uuid_code` - The uuid code of the client
    ///
    /// # Returns
    ///
    /// * `Option<(Token,String,DatabaseUserInfo)>`
    /// - The access token
    /// - The username
    /// - The database user info
    pub async fn oidc_check_session(
        &self,
        uuid_code: String,
    ) -> Option<(Token, String, DatabaseUserInfo)> {
        let mut oidc_sessions = self.oidc_sessions.write().await;
        let oidc_session = oidc_sessions.get_mut(&uuid_code);
        if oidc_session.is_none() {
            return None;
        }
        let oidc_session = oidc_session.unwrap();
        let name = if let Some(name) = oidc_session.name.clone() {
            name
        } else {
            oidc_session.id.clone()
        };
        let verified_emails = oidc_session.verified_emails.clone();
        if oidc_session.auth_token.is_some() {
            let res = self.db.get_user_for_oauth2(name, &verified_emails).await;
            if res.is_none() {
                log::debug!("oidc_check_session user not found");
                return None;
            }
            let (uuid_vec, username, db_user_info) = res.unwrap();
            if !db_user_info.active {
                log::debug!("oidc_check_session user not active");
                return None;
            }
            let token = self.get_access_token(uuid_vec).await;
            // User has completed the authorization flow
            oidc_sessions.remove(&uuid_code);
            return Some((token, username, db_user_info));
        }
        None
    }

    /// Get the users's personal address book guid
    pub async fn get_ab_personal_guid(&self, user_id: UserId) -> Option<String> {
        self.db.get_ab_personal_guid(user_id).await
    }

    /// Add a peer to an address book
    pub async fn add_ab_peer(&self, ab: &str, ab_peer: AbPeer) -> Option<()> {
        self.db.add_peer_to_ab(ab, ab_peer).await
    }

    /// Get all peers from an address book
    pub async fn get_ab_peers(&self, ab: &str) -> Option<Vec<AbPeer>> {
        self.db.get_peers_from_ab(ab).await
    }

    /// Delete a peer in an address book
    pub async fn delete_ab_peer(&self, ab: &str, peers_to_delete: Vec<String>) -> Option<()> {
        for peer in peers_to_delete {
            self.db.delete_peer_from_ab(ab, peer.as_str()).await;
        }
        Some(())
    }

    /// Get a peer from an address book
    pub async fn get_ab_peer(&self, ab: &str, peer: &str) -> Option<AbPeer> {
        self.db.get_ab_peer(ab, peer).await
    }

    /// Add a tag to an address book
    pub async fn add_ab_tag(&self, ab: &str, tag: AbTag) -> Option<()> {
        self.db.add_tag_to_ab(ab, tag).await
    }

    /// Get all tags from an address book
    pub async fn get_ab_tags(&self, ab: &str) -> Option<Vec<AbTag>> {
        self.db.get_ab_tags(ab).await
    }

    /// Get a tag from an address book
    pub async fn get_ab_tag(&self, ab: &str, tag: &str) -> Option<AbTag> {
        let ab_tag = self.db.get_ab_tag(ab, tag).await;
        if ab_tag.is_none() {
            return None;
        }
        let ab_tag = ab_tag.unwrap();
        Some(ab_tag)
    }

    /// Rename a tag in an address book
    pub async fn rename_ab_tag(&self, ab: &str, old_name: &str, tag: AbTag) -> Option<()> {
        self.db.rename_ab_tag(ab, old_name, tag).await
    }

    /// Delete some tags from an address book
    pub async fn delete_ab_tags(&self, ab: &str, tags_to_delete: Vec<String>) -> Option<()> {
        for tag in tags_to_delete {
            self.db.delete_tag_from_ab(ab, tag.as_str()).await;
        }
        Some(())
    }

    /// Add a user
    /// This function is used to add a user to the database
    pub async fn add_user(&self, user_parameters: AddUserRequest) -> Option<()> {
        self.db
            .add_user(
                user_parameters.name,
                user_parameters.password,
                user_parameters.email,
                user_parameters.is_admin,
                user_parameters.group_name,
            )
            .await
    }

    /// Change user status
    pub async fn user_change_status(
        &self,
        user: &str,
        disable: bool,
    ) -> Result<(), UserChangeError> {
        self.db.user_change_status(user, disable as u32).await
    }

    /// Get all users
    pub async fn get_all_users(
        &self,
        name: Option<&str>,
        email: Option<&str>,
        current: u32,
        page_size: u32,
    ) -> Option<Vec<UserListResponse>> {
        self.db.get_all_users(name, email, current, page_size).await
    }

    /// Update a user
    pub async fn user_update(
        &self,
        user_id: UserId,
        user_parameters: UpdateUserRequest,
    ) -> Result<(), UserChangeError> {
        self.db.user_update(user_id, user_parameters).await
    }

    /// Get all peers
    pub async fn get_all_peers(&self) -> Option<Vec<Peer>> {
        self.db.get_all_peers().await
    }

    /// What a user may do with an address book: 0 nothing, 1 read, 2 read and write, 3 everything.
    /// An administrator may do everything.
    pub async fn ab_access(&self, user: &AuthenticatedUserInfo, ab: &str) -> u32 {
        if self.is_current_user_admin(user).await.unwrap_or(false) {
            return 3;
        }
        self.db.get_ab_access(&user.user_id, ab).await
    }

    /// The names of the groups a user may see and reach (its own, and those its group may connect to);
    /// `None` for an administrator, who sees everything.
    pub async fn accessible_group_names(
        &self,
        user: &AuthenticatedUserInfo,
    ) -> Option<Vec<String>> {
        if self.is_current_user_admin(user).await.unwrap_or(false) {
            return None;
        }
        Some(self.db.get_accessible_group_names(&user.user_id).await)
    }

    /// The peers a user may see: all of them for an administrator; otherwise the devices of the users of the
    /// groups it may reach, and its own.
    pub async fn get_visible_peers(&self, user: &AuthenticatedUserInfo) -> Option<Vec<Peer>> {
        if self.is_current_user_admin(user).await.unwrap_or(false) {
            return self.db.get_all_peers().await;
        }
        let groups = self.db.get_accessible_groups(&user.user_id).await;
        self.db.get_peers_of_groups(&user.user_id, &groups).await
    }

    /// Records that a user logged in on a device: the device is then theirs.
    pub async fn record_device_login(&self, username: &str, device_id: &str) {
        self.db.set_peer_owner(username, device_id).await
    }

    /// Sets the groups a group may connect to and the groups that may connect to it (uuids or names).
    pub async fn set_group_access(
        &self,
        group: &str,
        outgoing: &[String],
        incoming: &[String],
    ) -> Option<()> {
        let guid = self.db.resolve_group(group).await?;
        self.db.set_group_access(&guid, outgoing, incoming).await
    }

    /// Get groups
    pub async fn get_groups(&self, offset: u32, page_size: u32) -> Option<Vec<Group>> {
        self.db.get_groups(offset, page_size).await
    }

    /// Get shared address books
    pub async fn get_shared_address_books(&self, user_id: UserId) -> Option<Vec<AddressBook>> {
        self.db.get_shared_address_books(user_id).await
    }

    pub async fn get_ab_rules(&self, offset: u32, page_size: u32, ab: &str) -> Option<Vec<AbRule>> {
        self.db.get_ab_rules(offset, page_size, ab).await
    }

    pub async fn delete_ab_rule(&self, rule: &str) -> Option<()> {
        self.db.delete_ab_rule(rule).await
    }

    pub async fn add_ab_rule(&self, rule: AbRule) -> Option<()> {
        self.db.add_ab_rule(rule).await
    }

    pub async fn get_peers_count(&self, platform: Platform) -> u32 {
        self.db.get_peers_count(platform).await
    }

    pub async fn get_cpus_count(&self) -> Vec<CpuCount> {
        self.db.get_cpus_count().await
    }

    pub async fn create_group(&self, name: &str, team: &str, note: &str) -> Option<()> {
        self.db.create_group(name, team, note).await
    }

    pub async fn update_group(&self, guid: &str, name: &str, team: &str, note: &str) -> Option<()> {
        self.db.update_group(guid, name, team, note).await
    }

    pub async fn get_group(&self, guid: &str) -> Option<Group> {
        self.db.get_group(guid).await
    }

    /// Deletes a group, see [`crate::database::DeleteGroupError`] for the reasons it may be kept.
    pub async fn delete_group(&self, guid: &str) -> Result<(), crate::database::DeleteGroupError> {
        self.db.delete_group(guid).await
    }

    /// Add a shared address book given its name and its owner
    /// It returns the guid of the shared address book
    ///
    /// # Arguments
    ///
    /// - `name` - The name of the shared address book
    ///
    /// - `owner` - The owner of the shared address book
    ///
    /// # Returns
    ///
    /// - `Option<String>` - The guid of the shared address book
    pub async fn add_shared_address_book(&self, name: &str, owner: &str) -> Option<String> {
        self.db.add_shared_address_book(name, owner).await
    }

    pub async fn delete_shared_address_book(&self, guid: &str) -> Option<()> {
        self.db.delete_shared_address_book(guid).await
    }

    pub async fn delete_shared_address_books(&self, shareds: Vec<String>) -> Option<()> {
        for shared in shareds {
            self.db.delete_shared_address_book(shared.as_str()).await;
        }
        Some(())
    }
    pub async fn update_shared_address_book(&self, guid: &str, name: &str) -> Option<()> {
        self.db.update_shared_address_book(guid, name).await
    }
}

#[cfg(test)]
mod session_tests {
    use super::*;
    use crate::password::UserPasswordInfo;

    fn temp_db(name: &str) -> std::path::PathBuf {
        let p =
            std::env::temp_dir().join(format!("sessions-{}-{}.sqlite3", name, std::process::id()));
        for ext in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{}", p.display(), ext));
        }
        p
    }

    async fn state_with_user(path: &std::path::Path) -> ApiState {
        let state = ApiState::new_with_db(path).await;
        state
            .add_user(AddUserRequest {
                name: "alice".into(),
                password: "pw-alice".into(),
                confirm_password: "pw-alice".into(),
                email: "a@example.org".into(),
                is_admin: false,
                group_name: "Default".into(),
            })
            .await;
        state
    }

    /// The session of a login is still valid after the server restarted, until the logout.
    #[tokio::test]
    async fn a_session_survives_a_restart_until_logout() {
        let path = temp_db("restart");
        let state = state_with_user(&path).await;
        let (_, token) = state
            .user_login(
                &"alice".to_string(),
                UserPasswordInfo::from_password("pw-alice"),
                false,
            )
            .await
            .expect("login");
        drop(state);

        // a new process: nothing in memory
        let state = ApiState::new_with_db(&path).await;
        let who = state
            .find_session(&token)
            .await
            .expect("session restored after the restart");
        assert_eq!(
            state.get_current_user_name(&who).await.as_deref(),
            Some("alice")
        );

        assert!(state.user_logout(&who).await.is_some());
        assert!(state.find_session(&token).await.is_none());
        drop(state);
        let state = ApiState::new_with_db(&path).await;
        assert!(
            state.find_session(&token).await.is_none(),
            "a logged out session is not restored"
        );
    }

    #[tokio::test]
    async fn an_unknown_token_is_refused() {
        let path = temp_db("unknown");
        let state = state_with_user(&path).await;
        assert!(state.find_session(&Token::new_random()).await.is_none());
    }

    async fn guid_of(state: &ApiState, name: &str) -> String {
        let users = state.get_all_users(Some(name), None, 1, 10).await.unwrap();
        users[0].guid.clone()
    }

    async fn names(state: &ApiState) -> Vec<String> {
        let users = state.get_all_users(None, None, 1, 10).await.unwrap();
        let mut names: Vec<String> = users.into_iter().map(|u| u.name).collect();
        names.sort();
        names
    }

    /// `ab_legacy` has a foreign key on the user: with an address book, the user was not deleted at all.
    #[tokio::test]
    async fn a_user_with_a_legacy_address_book_is_deleted() {
        let path = temp_db("legacy-ab");
        let state = state_with_user(&path).await;
        let guid = guid_of(&state, "alice").await;
        let user_id = utils::uuid_into_guid(&guid).unwrap();
        state
            .db
            .update_legacy_address_books(vec![(user_id.clone(), AddressBook::default())])
            .await
            .expect("address book saved");
        assert!(state.get_user_address_book(user_id.clone()).await.is_some());

        assert_eq!(state.user_delete(&guid).await, Ok(()));
        assert_eq!(names(&state).await, ["admin"]);
        assert!(state.get_user_address_book(user_id).await.is_none());
        assert_eq!(
            state.user_delete(&guid).await,
            Err(UserChangeError::NotFound)
        );
    }

    /// Nothing recreates an administrator, so the last active one is kept, whatever the way it is removed.
    #[tokio::test]
    async fn the_last_active_administrator_is_kept() {
        let path = temp_db("last-admin");
        let state = state_with_user(&path).await;
        let (admin, alice) = (
            guid_of(&state, "admin").await,
            guid_of(&state, "alice").await,
        );
        let set_admin = |guid: &str, is_admin: bool| {
            state.user_update(
                utils::uuid_into_guid(guid).unwrap(),
                UpdateUserRequest {
                    is_admin: Some(is_admin),
                    ..Default::default()
                },
            )
        };
        let refused = Err(UserChangeError::LastAdmin);
        assert_eq!(state.user_delete(&admin).await, refused);
        assert_eq!(state.user_change_status(&admin, false).await, refused);
        assert_eq!(set_admin(&admin, false).await, refused);

        // a disabled administrator does not count
        assert_eq!(set_admin(&alice, true).await, Ok(()));
        assert_eq!(state.user_change_status(&alice, false).await, Ok(()));
        assert_eq!(state.user_delete(&admin).await, refused);

        // with another active one, it can go, and a restart does not bring it back
        assert_eq!(state.user_change_status(&alice, true).await, Ok(()));
        assert_eq!(state.user_delete(&admin).await, Ok(()));
        drop(state);
        let state = ApiState::new_with_db(&path).await;
        assert_eq!(names(&state).await, ["alice"]);
    }
}

#[cfg(test)]
mod oauth2_account_tests {
    use super::*;

    /// An account is found through any verified address, never through the provider name.
    #[tokio::test]
    async fn oauth2_accounts_are_linked_by_verified_email() {
        let path = std::env::temp_dir().join(format!("oauth2-{}.sqlite3", std::process::id()));
        for ext in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{}", path.display(), ext));
        }
        let state = ApiState::new_with_db(&path).await;
        let lookup = |name: &str, emails: &[&str]| {
            let emails: Vec<String> = emails.iter().map(|e| e.to_string()).collect();
            let name = name.to_string();
            let db = &state.db;
            async move { db.get_user_for_oauth2(name, &emails).await }
        };

        // A secondary address, in another case, reaches the existing administrator
        let (_, name, info) = lookup("someone", &["x@example.net", "Admin@Example.org"])
            .await
            .unwrap();
        assert_eq!(name, "admin");
        assert!(info.admin);

        // Calling oneself "admin" gives a distinct account, disabled and without rights
        let (id, name, info) = lookup("admin", &["mallory@example.net"]).await.unwrap();
        assert_eq!(name, "mallory@example.net");
        assert!(!info.admin && !info.active);

        // The next sign-in of the same person finds that account again
        let (again, _, _) = lookup("admin", &["mallory@example.net"]).await.unwrap();
        assert_eq!(id, again);

        assert!(lookup("admin", &[]).await.is_none());
    }
}

#[cfg(test)]
mod peer_visibility_tests {
    use super::*;
    use crate::bearer::AuthenticatedUserInfo;
    use crate::password::UserPasswordInfo;

    fn temp_db(name: &str) -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!(
            "peers-{}-{}-{}.sqlite3",
            name,
            std::process::id(),
            uuid::Uuid::new_v4()
        ));
        for ext in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{}", p.display(), ext));
        }
        p
    }

    async fn insert_peer(state: &ApiState, id: &str, note: Option<&str>) {
        let mut conn = state.db.pool.acquire().await.unwrap();
        let guid = uuid::Uuid::new_v4().as_bytes().to_vec();
        let uuid = uuid::Uuid::new_v4().as_bytes().to_vec();
        sqlx::query(
            r#"INSERT INTO peer (guid, id, uuid, pk, status, note, info)
               VALUES (?, ?, ?, X'00', 1, ?, '{}')"#,
        )
        .bind(guid)
        .bind(id)
        .bind(uuid)
        .bind(note)
        .execute(&mut *conn)
        .await
        .unwrap();
    }

    /// `get_visible_peers` must populate `user`, `user_name`, `device_group_name`, and `note`
    /// for both non-admin (`get_peers_of_groups`) and admin (`get_all_peers`), and leave them
    /// empty when a peer has no owner or note (issue #124).
    #[tokio::test]
    async fn visible_peers_include_owner_user_and_group_names() {
        let path = temp_db("fields");
        let state = ApiState::new_with_db(&path).await;
        state
            .add_user(AddUserRequest {
                name: "alice".into(),
                password: "pw-alice".into(),
                confirm_password: "pw-alice".into(),
                email: "alice@example.org".into(),
                is_admin: false,
                group_name: "Default".into(),
            })
            .await;

        insert_peer(&state, "100000001", Some("Alice laptop")).await;
        insert_peer(&state, "100000002", None).await;
        // Only the first device has reported a hostname; the other one covers the missing case.
        sqlx::query(r#"UPDATE peer SET info = '{"hostname":"alice-pc"}' WHERE id = '100000001'"#)
            .execute(&mut *state.db.pool.acquire().await.unwrap())
            .await
            .unwrap();
        state.record_device_login("alice", "100000001").await;

        let (_, alice_token) = state
            .user_login(
                &"alice".to_string(),
                UserPasswordInfo::from_password("pw-alice"),
                false,
            )
            .await
            .expect("alice login");
        let alice_info = state.find_session(&alice_token).await.unwrap();

        // Non-admin path (get_peers_of_groups)
        let alice_peers = state
            .get_visible_peers(&alice_info)
            .await
            .expect("alice peers");
        assert_eq!(alice_peers.len(), 1);
        let owned = &alice_peers[0];
        assert_eq!(owned.id, "100000001");
        assert_eq!(
            owned.user,
            utils::guid_into_uuid(alice_info.user_id).unwrap()
        );
        assert_eq!(owned.user_name, "alice");
        assert_eq!(owned.device_group_name, "Default");
        assert_eq!(owned.note, "Alice laptop");
        assert_eq!(owned.info.device_name.as_deref(), Some("alice-pc"));
        assert_eq!(owned.info.hostname.as_deref(), Some("alice-pc"));

        // Admin path (get_all_peers)
        let (_, admin_token) = state
            .user_login(
                &"admin".to_string(),
                UserPasswordInfo::from_password("Hello,world!"),
                false,
            )
            .await
            .expect("admin login");
        let admin_info = state.find_session(&admin_token).await.unwrap();

        let all_peers = state
            .get_visible_peers(&admin_info)
            .await
            .expect("admin peers");
        assert_eq!(all_peers.len(), 2);

        let admin_owned = all_peers.iter().find(|p| p.id == "100000001").unwrap();
        assert_eq!(admin_owned.user_name, "alice");
        assert_eq!(admin_owned.device_group_name, "Default");
        assert_eq!(admin_owned.note, "Alice laptop");
        assert_eq!(admin_owned.info.device_name.as_deref(), Some("alice-pc"));
        assert!(!admin_owned.user.is_empty());

        let unassigned = all_peers.iter().find(|p| p.id == "100000002").unwrap();
        assert_eq!(unassigned.user, "");
        assert_eq!(unassigned.user_name, "");
        assert_eq!(unassigned.device_group_name, "");
        assert_eq!(unassigned.note, "");
        assert_eq!(unassigned.info.device_name, None);
    }
}
