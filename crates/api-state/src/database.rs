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
use crate::password::UserPasswordInfo;
use crate::types;
use crate::UserId;
use serde::Serialize;
use sqlx::{
    pool::PoolConnection,
    sqlite::{Sqlite, SqliteConnectOptions, SqliteJournalMode, SqlitePool},
    QueryBuilder, Row,
};
use std::env;
use std::path::Path;
use utils::guid_into_uuid;
use utils::types::AddressBook;
use utils::AbPeer;
use utils::AbRule;
use utils::AbTag;
use utils::CpuCount;
use utils::Group;
use utils::Peer;
use utils::Platform;
use utils::UpdateUserRequest;
use utils::UserListResponse;

use base64::prelude::{Engine as _, BASE64_STANDARD};

use uuid::Uuid;

/// Why [`Database::delete_group`] kept a group. The API maps them to 404, 409 and 500.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeleteGroupError {
    /// The guid is malformed or names no group.
    NotFound,
    /// Users still belong to the group; they must be moved first.
    NotEmpty,
    /// The database failed (details are logged).
    Internal,
}

/// Why a user was not disabled, demoted or deleted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UserChangeError {
    /// The user, or the group it is moved to, does not exist.
    NotFound,
    /// No active administrator would be left, and nothing recreates one.
    LastAdmin,
    /// The database failed (details are logged).
    Internal,
}

impl From<sqlx::Error> for UserChangeError {
    fn from(e: sqlx::Error) -> Self {
        log::error!("cannot change the user: {}", e);
        UserChangeError::Internal
    }
}

/// A change of the status, the role or the existence of a user.
struct UserChange {
    tx: sqlx::Transaction<'static, Sqlite>,
    had_admin: bool,
}

impl UserChange {
    /// `IMMEDIATE`: two administrators removing each other at the same time are handled one after the other.
    async fn begin(pool: &SqlitePool) -> Result<Self, UserChangeError> {
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
        let had_admin = Self::has_active_admin(&mut tx).await?;
        Ok(Self { tx, had_admin })
    }

    async fn has_active_admin(
        tx: &mut sqlx::Transaction<'static, Sqlite>,
    ) -> Result<bool, sqlx::Error> {
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM user WHERE role = 1 AND status = 1)")
            .fetch_one(&mut **tx)
            .await
    }

    /// Commits, unless it removes the last active administrator. The sessions of a user that is no longer active
    /// are forgotten: enabling the account again must not revive them.
    async fn commit(mut self, user_id: &UserId) -> Result<(), UserChangeError> {
        if self.had_admin && !Self::has_active_admin(&mut self.tx).await? {
            log::warn!("refused to remove the last active administrator");
            return Err(UserChangeError::LastAdmin);
        }
        sqlx::query(
            "DELETE FROM api_session WHERE user = ? \
             AND NOT EXISTS (SELECT 1 FROM user WHERE guid = api_session.user AND status = 1)",
        )
        .bind(user_id)
        .execute(&mut *self.tx)
        .await?;
        self.tx.commit().await?;
        Ok(())
    }
}

pub struct Database {
    pub(crate) pool: SqlitePool,
}

pub struct DatabaseConnection {
    conn: PoolConnection<Sqlite>,
}

pub struct DatabaseUserInfo {
    pub active: bool,
    pub admin: bool,
}

#[derive(Serialize, Debug)]
pub struct DatabaseUserPasswordInfo {
    pub password: String,
    pub username: String,
    pub user_id: UserId,
}

macro_rules! unwrap_or_return_tuple {
    ($first:expr, $opt:expr) => {
        match $opt {
            Some(v) => v,
            None => return ($first, None),
        }
    };
}

impl Database {
    pub async fn open<P: AsRef<Path>>(db_filename: P) -> Self {
        let db_opts = SqliteConnectOptions::new()
            .filename(db_filename.as_ref())
            .journal_mode(SqliteJournalMode::Wal)
            .create_if_missing(true);

        let pool = SqlitePool::connect_with(db_opts).await.unwrap();

        Self::init_db(&pool).await;

        Self { pool }
    }

    async fn init_db(pool: &SqlitePool) {
        let mut conn = pool.acquire().await.unwrap();
        // db.sql creates the default admin (password "Hello,world!"), only when there is no user

        // run migrations only if the db is empty
        let res = sqlx::query!(
            r#"
            SELECT
                name
            FROM
                sqlite_master
            WHERE
                type='table'
        "#
        )
        .fetch_all(&mut *conn)
        .await;
        if res.is_err() {
            log::debug!("init_db error: {:?}", res);
            return;
        }
        let res = res.unwrap();
        if res.len() > 0 {
            let migrator = sqlx::migrate!("../api-server/db_v2/migrations/");
            migrator.run(pool).await.unwrap();
        }

        // query_file! macro use path relative to Cargo.toml
        sqlx::query_file!("../api-server/db_v2/create/db.sql")
            .execute(&mut *conn)
            .await
            .unwrap();
        // Load and run migrations

        // The sessions of the API server. A plain query and not db.sql: the sqlx macros check db.sql at
        // compile time against a database that does not have this table yet.
        for statement in [
            "CREATE TABLE IF NOT EXISTS api_session (\
                token_hash blob primary key not null, \
                user blob not null, \
                created_at datetime not null default(current_timestamp)) without rowid",
            "CREATE INDEX IF NOT EXISTS index_api_session_user ON api_session (user)",
        ] {
            sqlx::query(statement).execute(&mut *conn).await.unwrap();
        }

        // The profile of a user (avatar and language). Added here and not by a sqlx migration because
        // migrations only run on a database that already has tables, while db.sql (a fresh database) is
        // type-checked by the sqlx macros at compile time and must not change under them. SQLite has no
        // `ADD COLUMN IF NOT EXISTS`, so the columns are looked up first.
        for (column, definition) in [("avatar", "TEXT"), ("language", "TEXT")] {
            let present: i64 =
                sqlx::query_scalar("SELECT COUNT(*) FROM pragma_table_info('user') WHERE name = ?")
                    .bind(column)
                    .fetch_one(&mut *conn)
                    .await
                    .unwrap_or(0);
            if present == 0 {
                sqlx::query(sqlx::AssertSqlSafe(format!(
                    "ALTER TABLE \"user\" ADD COLUMN {column} {definition}"
                )))
                .execute(&mut *conn)
                .await
                .unwrap();
            }
        }
    }

    /// Sessions older than this are forgotten.
    const SESSION_LIFETIME_DAYS: i64 = 90;

    fn token_hash(token: &utils::Token) -> Vec<u8> {
        use sha2::{Digest, Sha256};
        Sha256::digest(token.to_base64().as_bytes()).to_vec()
    }

    /// Remembers a session across restarts (a hash of the token is stored, not the token).
    pub async fn save_session(&self, token: &utils::Token, user_id: &UserId) {
        let res =
            sqlx::query("INSERT OR REPLACE INTO api_session (token_hash, user) VALUES (?, ?)")
                .bind(Self::token_hash(token))
                .bind(user_id.clone())
                .execute(&self.pool)
                .await;
        if let Err(e) = res {
            log::error!("cannot save the session: {}", e);
        }
    }

    pub async fn delete_session(&self, token: &utils::Token) {
        let res = sqlx::query("DELETE FROM api_session WHERE token_hash = ?")
            .bind(Self::token_hash(token))
            .execute(&self.pool)
            .await;
        if let Err(e) = res {
            log::error!("cannot delete the session: {}", e);
        }
    }

    /// Forgets the sessions that are too old, and those of users that are disabled or no longer exist.
    pub async fn purge_old_sessions(&self) {
        let res = sqlx::query(sqlx::AssertSqlSafe(format!(
            "DELETE FROM api_session WHERE created_at < datetime('now', '-{} days') \
             OR NOT EXISTS (SELECT 1 FROM user WHERE guid = api_session.user AND status = 1)",
            Self::SESSION_LIFETIME_DAYS
        )))
        .execute(&self.pool)
        .await;
        if let Err(e) = res {
            log::error!("cannot purge the old sessions: {}", e);
        }
    }

    /// The user of a remembered session, if the session and its (active) user still exist:
    /// (user id, name, admin).
    pub async fn find_session_user(&self, token: &utils::Token) -> Option<(UserId, String, bool)> {
        use sqlx::Row;
        let row = sqlx::query(
            "SELECT u.guid, u.name, u.role FROM api_session s JOIN user u ON u.guid = s.user \
             WHERE s.token_hash = ? AND u.status = 1",
        )
        .bind(Self::token_hash(token))
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| log::error!("cannot read the session: {}", e))
        .ok()??;
        let guid: Vec<u8> = row.try_get(0).ok()?;
        let name: String = row.try_get(1).ok()?;
        let role: i64 = row.try_get(2).ok()?;
        Some((guid, name, role == 1))
    }

    pub async fn find_user_by_name(
        &self,
        username: &str,
    ) -> (
        DatabaseConnection,
        Option<(UserId, Option<String>, DatabaseUserInfo)>,
    ) {
        let mut conn = DatabaseConnection {
            conn: self.pool.acquire().await.unwrap(),
        };

        let res = unwrap_or_return_tuple!(
            conn,
            sqlx::query!(
                r#"
            SELECT
                guid,
                status,
                role,
                email
            FROM
                user
            WHERE
                name = ?
        "#,
                username
            )
            .fetch_one(&mut *conn.conn)
            .await
            .ok()
        );

        let user_id: UserId = res.guid;
        let email = res.email;
        let dbi = DatabaseUserInfo {
            active: res.status == 1,
            admin: res.role == 1,
        };

        (conn, Some((user_id, email, dbi)))
    }

    pub async fn get_user_hashed_password(
        &self,
        mut conn: DatabaseConnection,
        user_id: UserId,
    ) -> (DatabaseConnection, Option<DatabaseUserPasswordInfo>) {
        let res = unwrap_or_return_tuple!(
            conn,
            sqlx::query!(
                r#"
            SELECT
                guid,
                name,
                password
            FROM
                user
            WHERE
                guid = ?
        "#,
                user_id
            )
            .fetch_one(&mut *conn.conn)
            .await
            .ok()
        );

        let dbpi = DatabaseUserPasswordInfo {
            password: res.password,
            username: res.name,
            user_id: res.guid,
        };

        (conn, Some(dbpi))
    }

    /// Get the hashed password info for a user with the given username
    ///
    /// # Arguments
    /// * `conn` - The database connection
    /// * `username` - The username of the user
    ///
    /// # Returns
    /// * `DatabaseConnection` - The database connection
    /// * `Option<DatabaseUserPasswordInfo>` - The hashed password info for the user if the user exists, `None` otherwise
    pub async fn get_user_hashed_password_with_username(
        &self,
        mut conn: DatabaseConnection,
        username: String,
    ) -> (DatabaseConnection, Option<DatabaseUserPasswordInfo>) {
        let res = unwrap_or_return_tuple!(
            conn,
            sqlx::query!(
                r#"
            SELECT
                guid,
                name,
                password
            FROM
                user
            WHERE
                name = ?
        "#,
                username
            )
            .fetch_one(&mut *conn.conn)
            .await
            .ok()
        );

        let dbpi = DatabaseUserPasswordInfo {
            password: res.password,
            username: res.name,
            user_id: res.guid,
        };

        (conn, Some(dbpi))
    }

    pub async fn get_legacy_address_book(&self, user_id: UserId) -> Option<AddressBook> {
        let mut conn = self.pool.acquire().await.unwrap();

        let res = sqlx::query!(
            r#"
            SELECT
                ab as "ab!: String"
            FROM
                ab_legacy
            WHERE
                user_guid = ?
        "#,
            user_id
        )
        .fetch_one(&mut *conn)
        .await
        .ok()?;

        let ab = AddressBook {
            ab: res.ab,
            ..Default::default()
        };

        Some(ab)
    }

    // Update user password
    // first check if password is correct
    // if correct, update password
    // if not correct, return error
    pub async fn update_user_password(
        &self,
        username: String,
        old_password: String,
        new_password: String,
    ) -> Option<()> {
        let conn = DatabaseConnection {
            conn: self.pool.acquire().await.unwrap(),
        };
        let (_, dbpi) = self
            .get_user_hashed_password_with_username(conn, username)
            .await;

        if dbpi.is_none() {
            return None;
        }

        let dbpi = dbpi.unwrap();
        let user_id = dbpi.user_id.clone();
        let old_password_info = UserPasswordInfo::from_password(old_password.as_str());
        if !old_password_info.check(dbpi) {
            return None;
        }
        let new_password_hashed = UserPasswordInfo::hash_password(new_password.as_str());
        let mut tx = self.pool.begin().await.unwrap();
        let res = sqlx::query!(
            r#"
            UPDATE
                user
            SET
                password = ?
            WHERE
                guid = ?
        "#,
            new_password_hashed,
            user_id
        )
        .execute(&mut *tx)
        .await
        .ok()?
        .rows_affected();
        tx.commit().await.ok()?;
        if res == 0 {
            return None;
        }
        Some(())
    }

    // reset user password
    pub async fn reset_user_password(&self, username: String, new_password: String) -> Option<()> {
        let new_password_hashed = UserPasswordInfo::hash_password(new_password.as_str());
        let mut tx = self.pool.begin().await.unwrap();
        let res = sqlx::query!(
            r#"
            UPDATE
                user
            SET
                password = ?
            WHERE
                name = ?
        "#,
            new_password_hashed,
            username
        )
        .execute(&mut *tx)
        .await
        .ok()?
        .rows_affected();
        tx.commit().await.ok()?;
        if res == 0 {
            return None;
        }
        Some(())
    }

    pub async fn update_legacy_address_books(
        &self,
        mut values: Vec<(UserId, AddressBook)>,
    ) -> Option<()> {
        let mut tx = self.pool.begin().await.unwrap();

        let mut query_builder: QueryBuilder<Sqlite> = QueryBuilder::new(
            // Note the trailing space; most calls to `QueryBuilder` don't automatically insert
            // spaces as that might interfere with identifiers or quoted strings where exact
            // values may matter.
            "INSERT OR REPLACE INTO ab_legacy (user_guid, ab) ",
        );

        let values_count = values.len() as u64;

        // Note that `.into_iter()` wasn't needed here since `users` is already an iterator.
        query_builder.push_values(values.drain(..), |mut b, value| {
            b.push_bind(value.0).push_bind(value.1.ab);
        });

        let query = query_builder.build();

        let res = query.execute(&mut *tx).await.ok()?.rows_affected();

        if res != values_count {
            return None;
        }

        tx.commit().await.ok()?;

        Some(())
    }

    pub async fn ui_get_all_users(&self) -> Option<Vec<types::UserInfo>> {
        let mut conn = self.pool.acquire().await.unwrap();
        let res = sqlx::query_as!(
            types::UserInfo,
            r#"
            SELECT
                user.guid as id,
                user.status as "active!: bool",
                user.role as "admin!: bool",
                user.name as username,
                user.password,
                ab_legacy.ab as "address_book!: String"
            FROM
                user
                LEFT JOIN ab_legacy
                    ON ab_legacy.user_guid = user.guid
            "#
        )
        .fetch_all(&mut *conn)
        .await
        .ok()?;

        Some(res)
    }

    pub async fn ui_get_user_info(&self, username: String) -> Option<types::UserInfo> {
        let mut conn = self.pool.acquire().await.unwrap();
        let res = sqlx::query_as!(
            types::UserInfo,
            r#"
            SELECT
                user.guid as id,
                user.status as "active!: bool",
                user.role as "admin!: bool",
                user.name as username,
                user.password,
                ab_legacy.ab as "address_book!: String" 
            FROM
                user
                LEFT JOIN ab_legacy
                    ON ab_legacy.user_guid = user.guid
            WHERE
                user.name = ?
            "#,
            username
        )
        .fetch_one(&mut *conn)
        .await
        .ok()?;

        Some(res)
    }

    pub async fn create_user(
        &self,
        username: String,
        password: String,
        admin: bool,
    ) -> Option<UserId> {
        let password_hashed = UserPasswordInfo::hash_password(password.as_str());
        let mut tx = self.pool.begin().await.unwrap();
        let _res = sqlx::query!(
            r#"
            INSERT INTO
                user (status, role, name, password)
            VALUES
                (1, ?, ?, ?)
        "#,
            admin,
            username,
            password_hashed
        )
        .execute(&mut *tx)
        .await
        .ok()?;

        let user_id: (Vec<u8>,) = sqlx::query_as("SELECT last_insert_rowid()")
            .fetch_one(&mut *tx)
            .await
            .ok()?;

        tx.commit().await.ok()?;
        Some(user_id.0 as UserId)
    }

    /// Delete a user and its address books, and end its sessions. Returns the guid of the user.
    pub async fn delete_user(&self, uuid: &str) -> Result<UserId, UserChangeError> {
        let user_id = Uuid::parse_str(uuid)
            .map_err(|_| {
                log::error!("delete user error: {:?}", uuid);
                UserChangeError::NotFound
            })?
            .as_bytes()
            .to_vec();
        let mut change = UserChange::begin(&self.pool).await?;
        // the user goes last: ab_legacy has a foreign key on it
        for statement in [
            "DELETE FROM ab_legacy WHERE user_guid = ?",
            "DELETE FROM ab WHERE owner = ?",
        ] {
            sqlx::query(statement)
                .bind(&user_id)
                .execute(&mut *change.tx)
                .await?;
        }
        let deleted = sqlx::query("DELETE FROM user WHERE guid = ?")
            .bind(&user_id)
            .execute(&mut *change.tx)
            .await?
            .rows_affected();
        if deleted == 0 {
            return Err(UserChangeError::NotFound);
        }
        change.commit(&user_id).await?;
        Ok(user_id)
    }

    pub async fn update_systeminfo(&self, systeminfo: utils::SystemInfo) -> Option<()> {
        let mut tx = self.pool.begin().await.unwrap();
        let mut systeminfo = systeminfo;
        let uuid = systeminfo.uuid.clone().unwrap();

        let uuid_decoded = BASE64_STANDARD.decode(uuid);
        if uuid_decoded.is_ok() {
            let uuid_decoded = uuid_decoded.unwrap();
            log::debug!(
                "uuid_decoded: {:?} {:?}",
                uuid_decoded,
                String::from_utf8(uuid_decoded.clone())
            );
            // get old info (if any for keeping ip setted by hbbs)
            let res = sqlx::query!(
                r#"SELECT info as "info!: String" FROM peer WHERE uuid = ?"#,
                uuid_decoded
            )
            .fetch_one(&mut *tx)
            .await;
            if res.is_err() {
                log::debug!("peer select error: {:?}", res);
                return None;
            } else {
                let res = res.unwrap();
                let old_systeminfo: utils::SystemInfo =
                    rocket::serde::json::from_str(&res.info).unwrap();
                systeminfo.ip = old_systeminfo.ip.clone();
            }
            let systeminfo_string = rocket::serde::json::to_string(&systeminfo).unwrap();
            log::debug!("systeminfo_string: {:?}", systeminfo_string);
            let res = sqlx::query!(
                r#"UPDATE peer SET info = ? WHERE uuid = ?"#,
                systeminfo_string,
                uuid_decoded
            )
            .execute(&mut *tx)
            .await
            .ok()?
            .rows_affected();
            tx.commit().await.ok()?;
            if res == 0 {
                return None;
            } else {
                return Some(());
            }
        }
        Some(())
    }

    pub async fn update_heartbeat(&self, heartbeat: utils::HeartbeatRequest) -> Option<()> {
        let uuid = heartbeat.uuid.clone();
        let uuid_decoded = BASE64_STANDARD.decode(uuid);
        if uuid_decoded.is_ok() {
            let uuid_decoded = uuid_decoded.unwrap();
            log::debug!(
                "uuid_decoded: {:?} {:?}",
                uuid_decoded,
                String::from_utf8(uuid_decoded.clone())
            );
            let res = sqlx::query!(
                r#"UPDATE peer SET last_online = current_timestamp WHERE uuid = ?"#,
                uuid_decoded
            )
            .execute(&self.pool)
            .await;
            if res.is_err() {
                log::debug!("update_heartbeat error: {:?}", res);
                return None;
            }
            let res = res.unwrap().rows_affected();

            if res == 0 {
                return None;
            } else {
                log::debug!("update_heartbeat row affected: {:?}", res);
                return Some(());
            }
        }
        None
    }

    /// Finds, or creates, the local account of a person who signed in with a provider.
    ///
    /// Accounts are linked by verified e-mail address only. The name given by the provider is chosen
    /// by its owner: matching on it would let anyone named `admin` take over the `admin` account.
    ///
    /// The addresses are tried in order and the first one that belongs to an account wins. When none
    /// does, an account is created for the first address: active if `OAUTH2_CREATE_USER=1`,
    /// otherwise disabled until an administrator enables it.
    ///
    /// # Arguments
    /// * `name` - name given by the provider, used only to name a new account
    /// * `verified_emails` - addresses vouched for by the provider, the primary one first
    ///
    /// # Returns
    /// The id, name and rights of the account. `None` when there is no verified address, when one
    /// address matches several accounts, or on a database error; the reason is logged.
    pub async fn get_user_for_oauth2(
        &self,
        name: String,
        verified_emails: &[String],
    ) -> Option<(UserId, String, DatabaseUserInfo)> {
        let Some(primary_email) = verified_emails.first() else {
            log::warn!("OAuth2 sign-in of {name:?} refused: no verified e-mail address");
            return None;
        };
        let mut conn = self.pool.acquire().await.unwrap();

        for email in verified_emails {
            // E-mail addresses are compared without case, while the unique index is case-sensitive:
            // two accounts can therefore match, and picking one of them would be a guess
            let mut rows = sqlx::query(
                "SELECT guid, status, role, name FROM user WHERE email = ? COLLATE NOCASE",
            )
            .bind(email)
            .fetch_all(&mut *conn)
            .await
            .map_err(|e| log::error!("get_user_for_oauth2 error: {e:?}"))
            .ok()?;
            if rows.len() > 1 {
                log::warn!("OAuth2 sign-in refused: several accounts use the address {email:?}");
                return None;
            }
            if let Some(row) = rows.pop() {
                let info = DatabaseUserInfo {
                    active: row.get::<i64, _>("status") == 1,
                    admin: row.get::<i64, _>("role") == 1,
                };
                return Some((row.get("guid"), row.get("name"), info));
            }
        }

        // Names are unique: a new person must not collide with, nor be confused with, an account
        // that already has this name
        let taken: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM user WHERE name = ?")
            .bind(&name)
            .fetch_one(&mut *conn)
            .await
            .map_err(|e| log::error!("get_user_for_oauth2 error: {e:?}"))
            .ok()?;
        let account_name = if taken == 0 {
            name
        } else {
            primary_email.clone()
        };
        let active = env::var("OAUTH2_CREATE_USER").is_ok_and(|value| value == "1");
        let user_guid = Uuid::new_v4().as_bytes().to_vec();
        // Nobody knows this password: the account signs in through the provider until an
        // administrator sets another one
        let password = UserPasswordInfo::hash_password(&Uuid::new_v4().to_string());
        sqlx::query(
            "INSERT INTO user(guid, grp, team, status, role, name, email, password) \
             VALUES (?, (SELECT guid FROM grp WHERE name = 'Default'), \
             (SELECT guid FROM team WHERE name = 'Default'), ?, 0, ?, ?, ?)",
        )
        .bind(&user_guid)
        .bind(active)
        .bind(&account_name)
        .bind(primary_email)
        .bind(password)
        .execute(&mut *conn)
        .await
        .map_err(|e| log::error!("get_user_for_oauth2 cannot create the account: {e:?}"))
        .ok()?;
        // Every account owns a personal address book
        sqlx::query(
            "INSERT OR IGNORE INTO ab(guid, name, owner, personal, info) VALUES (?, ?, ?, 1, '{}')",
        )
        .bind(Uuid::new_v4().as_bytes().to_vec())
        .bind(format!("{account_name}'s Personal Address Book"))
        .bind(&user_guid)
        .execute(&mut *conn)
        .await
        .map_err(|e| log::error!("get_user_for_oauth2 cannot create the address book: {e:?}"))
        .ok()?;

        let info = DatabaseUserInfo {
            active,
            admin: false,
        };
        Some((user_guid, account_name, info))
    }

    pub async fn get_personal_address_book(&self, user_id: UserId) {
        let mut conn = self.pool.acquire().await.unwrap();

        let _res = sqlx::query!(
            r#"
            SELECT
                guid
            FROM
                ab
            WHERE
                owner = ?
                AND personal = 1
        "#,
            user_id
        )
        .fetch_one(&mut *conn)
        .await
        .ok();
    }

    /// Get the personal address book guid for a user
    /// if the user is inactive (status != 1) return None
    pub async fn get_ab_personal_guid(&self, user_id: UserId) -> Option<String> {
        let mut conn = self.pool.acquire().await.unwrap();

        let res = sqlx::query!(
            r#"
            SELECT
                a.guid
            FROM
                ab as a, user as u
            WHERE
                u.guid = ?
                AND a.personal = 1
                AND a.owner = u.guid
                AND u.status = 1
        "#,
            user_id
        )
        .fetch_one(&mut *conn)
        .await;
        if res.is_err() {
            log::error!("get_ab_personal_guid error: {:?}", res);
            return None;
        }

        let res = res.unwrap();
        let guid_u8: Result<[u8; 16], _> = res.guid.try_into();
        if guid_u8.is_err() {
            log::error!("get_ab_personal_guid error: {:?}", guid_u8);
            return None;
        }
        let guid_u8: [u8; 16] = guid_u8.unwrap();
        let guid = Uuid::from_bytes(guid_u8).to_string();
        Some(guid)
    }

    /// Add a peer to the address book
    pub async fn add_peer_to_ab(&self, ab: &str, ab_peer: AbPeer) -> Option<()> {
        let mut conn = self.pool.acquire().await.unwrap();
        let ab_guid = Uuid::parse_str(ab);
        if ab_guid.is_err() {
            log::error!("add_peer_to_ab error: {:?}", ab_guid);
            return None;
        }
        let ab_guid = ab_guid.unwrap().as_bytes().to_vec();
        let ab_peer_guid = Uuid::new_v4().as_bytes().to_vec();
        let ab_peer_json = rocket::serde::json::to_string(&ab_peer).unwrap();
        let res = sqlx::query!(
            r#"
            -- must be improved !
            DELETE FROM ab_peer WHERE ab = ? AND id = ?;
            INSERT OR IGNORE INTO ab_peer (
                guid,
                ab,
                peer,
                id,
                note,
                created_at,
                info
                )
                VALUES (?, ?, (select guid from peer where id = ?), ?, ?, current_timestamp, ?)
        "#,
            ab_guid,
            ab_peer.id,
            ab_peer_guid,
            ab_guid,
            ab_peer.id,
            ab_peer.id,
            "",
            ab_peer_json
        )
        .execute(&mut *conn)
        .await;
        if res.is_err() {
            log::error!("add_peer_to_ab error: {:?}", res);
            return None;
        }
        Some(())
    }

    pub async fn get_peers_from_ab(&self, ab: &str) -> Option<Vec<AbPeer>> {
        let mut conn = self.pool.acquire().await.unwrap();
        let ab_guid = Uuid::parse_str(ab);
        if ab_guid.is_err() {
            log::error!("get_peers_from_ab error: {:?}", ab_guid);
            return None;
        }
        let ab_guid = ab_guid.unwrap().as_bytes().to_vec();
        let res = sqlx::query!(
            r#"
            SELECT
                info
            FROM
                ab_peer
            WHERE
                ab_peer.ab = ?
        "#,
            ab_guid
        )
        .fetch_all(&mut *conn)
        .await;
        if res.is_err() {
            log::error!("get_peers_from_ab error: {:?}", res);
            return None;
        }
        let res = res.unwrap();
        let mut ab_peers = Vec::new();
        for row in res {
            let ab_peer: AbPeer = rocket::serde::json::from_str(&row.info).unwrap();
            log::debug!("ab_peer: {:?}", ab_peer);
            ab_peers.push(ab_peer);
        }
        Some(ab_peers)
    }

    pub async fn delete_peer_from_ab(&self, ab: &str, id: &str) -> Option<()> {
        let mut conn = self.pool.acquire().await.unwrap();
        let ab_guid = Uuid::parse_str(ab);
        if ab_guid.is_err() {
            log::error!("delete_peer_from_ab error: {:?}", ab_guid);
            return None;
        }
        let ab_guid = ab_guid.unwrap().as_bytes().to_vec();
        let res = sqlx::query!(
            r#"
            DELETE FROM ab_peer WHERE ab = ? AND id = ?
        "#,
            ab_guid,
            id
        )
        .execute(&mut *conn)
        .await;
        if res.is_err() {
            log::error!("delete_peer_from_ab error: {:?}", res);
            return None;
        }
        Some(())
    }

    pub async fn get_ab_peer(&self, ab: &str, id: &str) -> Option<AbPeer> {
        let mut conn = self.pool.acquire().await.unwrap();
        let ab_guid = Uuid::parse_str(ab);
        if ab_guid.is_err() {
            log::error!("get_ab_peer error: {:?}", ab_guid);
            return None;
        }
        let ab_guid = ab_guid.unwrap().as_bytes().to_vec();
        let res = sqlx::query!(
            r#"
            SELECT
                info
            FROM
                ab_peer
            WHERE
                ab_peer.ab = ? AND ab_peer.id = ?
        "#,
            ab_guid,
            id
        )
        .fetch_one(&mut *conn)
        .await;
        if res.is_err() {
            log::error!("get_ab_peer error: {:?}", res);
            return None;
        }
        let res = res.unwrap();
        let ab_peer: AbPeer = rocket::serde::json::from_str(&res.info).unwrap();
        Some(ab_peer)
    }

    pub async fn add_tag_to_ab(&self, ab: &str, tag: AbTag) -> Option<()> {
        let mut conn = self.pool.acquire().await.unwrap();
        let ab_guid = Uuid::parse_str(ab);
        if ab_guid.is_err() {
            log::error!("add_tag_to_ab error: {:?}", ab_guid);
            return None;
        }
        let ab_guid = ab_guid.unwrap().as_bytes().to_vec();
        let res = sqlx::query!(
            r#"
            DELETE FROM ab_tag WHERE ab = ? AND name = ?;
            INSERT OR IGNORE INTO ab_tag (ab, name, color) VALUES (?, ?, ?)
        "#,
            ab_guid,
            tag.name,
            ab_guid,
            tag.name,
            tag.color
        )
        .execute(&mut *conn)
        .await;
        if res.is_err() {
            log::error!("add_tag_to_ab error: {:?}", res);
            return None;
        }
        Some(())
    }

    pub async fn get_ab_tags(&self, ab: &str) -> Option<Vec<AbTag>> {
        let mut conn = self.pool.acquire().await.unwrap();
        let ab_guid = Uuid::parse_str(ab);
        if ab_guid.is_err() {
            log::error!("get_ab_tags error: {:?}", ab_guid);
            return None;
        }
        let ab_guid = ab_guid.unwrap().as_bytes().to_vec();
        let res = sqlx::query!(
            r#"
            SELECT
                name,
                color
            FROM
                ab_tag
            WHERE
                ab = ?
        "#,
            ab_guid
        )
        .fetch_all(&mut *conn)
        .await;
        if res.is_err() {
            log::error!("get_ab_tags error: {:?}", res);
            return None;
        }
        let res = res.unwrap();
        let mut ab_tags = Vec::new();
        for row in res {
            let ab_tag = AbTag {
                name: row.name,
                color: row.color as u32,
            };
            ab_tags.push(ab_tag);
        }
        Some(ab_tags)
    }

    pub async fn get_ab_tag(&self, ab: &str, tag: &str) -> Option<AbTag> {
        let mut conn = self.pool.acquire().await.unwrap();
        let ab_guid = Uuid::parse_str(ab);
        if ab_guid.is_err() {
            log::error!("get_ab_tag error: {:?}", ab_guid);
            return None;
        }
        let ab_guid = ab_guid.unwrap().as_bytes().to_vec();
        let res = sqlx::query!(
            r#"
            SELECT
                name,
                color
            FROM
                ab_tag
            WHERE
                ab = ?
                AND name = ?
        "#,
            ab_guid,
            tag
        )
        .fetch_all(&mut *conn)
        .await;
        if res.is_err() {
            log::error!("get_ab_tags error: {:?}", res);
            return None;
        }
        let res = res.unwrap();
        if res.len() == 0 {
            return None;
        }
        let ab_tag = AbTag {
            name: res[0].name.clone(),
            color: res[0].color as u32,
        };
        Some(ab_tag)
    }

    pub async fn rename_ab_tag(&self, ab: &str, old_name: &str, tag: AbTag) -> Option<()> {
        let mut conn = self.pool.acquire().await.unwrap();
        let ab_guid = Uuid::parse_str(ab);
        if ab_guid.is_err() {
            log::error!("rename_ab_tag error: {:?}", ab_guid);
            return None;
        }
        let ab_guid = ab_guid.unwrap().as_bytes().to_vec();
        let res = sqlx::query!(
            r#"
            UPDATE ab_tag SET name = ?, color = ? WHERE ab = ? AND name = ?
        "#,
            tag.name,
            tag.color,
            ab_guid,
            old_name
        )
        .execute(&mut *conn)
        .await;
        if res.is_err() {
            log::error!("rename_ab_tag error: {:?}", res);
            return None;
        }
        Some(())
    }

    pub async fn delete_tag_from_ab(&self, ab: &str, tag: &str) -> Option<()> {
        let mut conn = self.pool.acquire().await.unwrap();
        let ab_guid = Uuid::parse_str(ab);
        if ab_guid.is_err() {
            log::error!("delete_tag_from_ab error: {:?}", ab_guid);
            return None;
        }
        let ab_guid = ab_guid.unwrap().as_bytes().to_vec();
        let res = sqlx::query!(
            r#"
            DELETE FROM ab_tag WHERE ab = ? AND name = ?
        "#,
            ab_guid,
            tag
        )
        .execute(&mut *conn)
        .await;
        if res.is_err() {
            log::error!("delete_tag_from_ab error: {:?}", res);
            return None;
        }
        Some(())
    }

    pub async fn add_user(
        &self,
        name: String,
        password: String,
        email: String,
        is_admin: bool,
        group_name: String,
    ) -> Option<()> {
        let mut conn = self.pool.acquire().await.unwrap();
        let user_guid = Uuid::new_v4().as_bytes().to_vec();
        // Create a personal address book name based on the user name
        let ab_name = format!("{}'s Personal Address Book", name);
        // Check if the group exists
        let res = sqlx::query!(
            r#"
            SELECT
                guid
            FROM
                grp
            WHERE
                name = ?
        "#,
            group_name
        )
        .fetch_all(&mut *conn)
        .await;
        if res.is_err() {
            log::error!("add_user error: {:?}", res);
            return None;
        }
        let res = res.unwrap();
        if res.len() == 0 {
            return None;
        }
        let group_guid: Vec<u8> = res[0].guid.clone();
        let ab_guid = Uuid::new_v4().as_bytes().to_vec();
        let password_hashed = UserPasswordInfo::hash_password(password.as_str());
        let res = sqlx::query!(
            r#"
            INSERT OR IGNORE INTO user(guid, grp, team, status, role, name, password, email)
                VALUES (?,
                    ?,
                    (SELECT guid FROM team  WHERE name = 'Default'), 1, ?, ?, ?, ?);
            INSERT OR IGNORE INTO ab(guid, name, owner, personal, info)
                VALUES (?,?,?,1,'{}');
            "#,
            user_guid,
            group_guid,
            is_admin,
            name,
            password_hashed,
            email,
            ab_guid,
            ab_name,
            user_guid
        )
        .execute(&mut *conn)
        .await;
        if res.is_err() {
            log::error!("add_user error: {:?}", res);
            return None;
        }
        Some(())
    }

    /// Change user status
    /// if status is 1, the user is active
    /// if status is 0, the user is inactive
    pub async fn user_change_status(&self, uuid: &str, status: u32) -> Result<(), UserChangeError> {
        let guid = Uuid::parse_str(uuid)
            .map_err(|e| {
                log::error!("change_user_status error: {:?}", e);
                UserChangeError::NotFound
            })?
            .as_bytes()
            .to_vec();
        let mut change = UserChange::begin(&self.pool).await?;
        sqlx::query("UPDATE user SET status = ? WHERE guid = ?")
            .bind(status)
            .bind(&guid)
            .execute(&mut *change.tx)
            .await?;
        change.commit(&guid).await
    }

    /// Writes a consistent copy of the database to `path`, which must not exist (`VACUUM INTO`): safe while
    /// the server runs, and the copy has no `-wal` file.
    pub async fn backup_to(&self, path: &Path) -> Result<(), sqlx::Error> {
        sqlx::query("VACUUM INTO ?")
            .bind(path.to_string_lossy().into_owned())
            .execute(&self.pool)
            .await
            .map(|_| ())
    }

    /// Runs `SELECT 1`, bounded to 2 seconds.
    pub async fn ping(&self) -> bool {
        let query = sqlx::query("SELECT 1").execute(&self.pool);
        matches!(
            tokio::time::timeout(std::time::Duration::from_secs(2), query).await,
            Ok(Ok(_))
        )
    }

    pub async fn get_all_users(
        &self,
        name: Option<&str>,
        email: Option<&str>,
        current: u32,
        page_size: u32,
    ) -> Option<Vec<UserListResponse>> {
        let mut conn = self.pool.acquire().await.unwrap();
        let mut email_filter = "%";
        let mut name_filter = "%";
        if email.is_some() {
            email_filter = email.unwrap();
        }
        if name.is_some() {
            name_filter = name.unwrap();
        }
        let current = {
            if current < 1 {
                1
            } else {
                current
            }
        };
        let offset = ((current - 1) * page_size) as i32;
        let page_size = page_size as i32;

        let res = sqlx::query!(
            r#"
            SELECT
                user.guid as id,
                user.status as "active!: i32",
                user.role as "admin!: bool",
                user.name as username,
                user.email as email,
                user.note as note,
                grp.name as group_name
            FROM
                user
                LEFT JOIN grp
                    ON user.grp = grp.guid
            WHERE
                user.name LIKE ?
                AND user.email LIKE ?
            LIMIT ?
            OFFSET ?
        "#,
            name_filter,
            email_filter,
            page_size,
            offset
        )
        .fetch_all(&mut *conn)
        .await;
        if res.is_err() {
            log::error!("get_all_users error: {:?}", res);
            return None;
        }
        let res = res.unwrap();
        let mut users: Vec<UserListResponse> = Vec::new();
        for row in res {
            let guid_u8: Result<[u8; 16], _> = row.id.try_into();
            if guid_u8.is_err() {
                log::error!("get_ab_personal_guid error: {:?}", guid_u8);
                return None;
            }
            let guid_u8: [u8; 16] = guid_u8.unwrap();
            let guid = Uuid::from_bytes(guid_u8).to_string();
            let user = UserListResponse {
                guid: guid,
                name: row.username,
                email: row.email.unwrap_or("".to_string()),
                note: row.note,
                status: row.active,
                is_admin: row.admin,
                group_name: row.group_name.unwrap_or("Defaut".to_string()),
            };
            users.push(user);
        }
        Some(users)
    }

    pub async fn user_update(
        &self,
        user_id: UserId,
        user_parameters: UpdateUserRequest,
    ) -> Result<(), UserChangeError> {
        let mut change = UserChange::begin(&self.pool).await?;
        let mut query = "UPDATE user SET ".to_string();
        let mut query_params = Vec::new();
        if user_parameters.name.is_some() && user_parameters.name.clone().unwrap().len() > 0 {
            query.push_str("name = ?, ");
            query_params.push(user_parameters.name.unwrap());
        }
        if user_parameters.email.is_some() && user_parameters.email.clone().unwrap().len() > 0 {
            query.push_str("email = ?, ");
            query_params.push(user_parameters.email.unwrap());
        }
        if user_parameters.note.is_some() && user_parameters.note.clone().unwrap().len() > 0 {
            query.push_str("note = ?, ");
            query_params.push(user_parameters.note.unwrap());
        }
        if user_parameters.password.is_some()
            && user_parameters.confirm_password.is_some()
            && user_parameters.password.clone().unwrap().len() > 0
            && user_parameters.confirm_password.clone().unwrap().len() > 0
        {
            let password = user_parameters.password.unwrap();
            let confirm_password = user_parameters.confirm_password.unwrap();
            if password == confirm_password {
                let password_hashed = UserPasswordInfo::hash_password(password.as_str());
                query.push_str("password = ?, ");
                query_params.push(password_hashed);
            }
        }
        if let Some(status) = user_parameters.status {
            query.push_str("status = ?, ");
            query_params.push(status.to_string());
        }
        if let Some(is_admin) = user_parameters.is_admin {
            query.push_str("role = ?, ");
            query_params.push(if is_admin { "1" } else { "0" }.to_string());
        }
        // The group travels by name (that is what the web console sends). It is only applied when it names an
        // existing group: silently ignoring it, or storing a dangling reference, would leave the user in the wrong
        // group while the caller is told that everything went well (issue #110).
        if let Some(group_name) = user_parameters
            .group_name
            .as_deref()
            .filter(|g| !g.is_empty())
        {
            let group_exists = sqlx::query("SELECT guid FROM grp WHERE name = ?")
                .bind(group_name)
                .fetch_optional(&mut *change.tx)
                .await?;
            if group_exists.is_none() {
                log::error!("user_update: the group {:?} does not exist", group_name);
                return Err(UserChangeError::NotFound);
            }
            query.push_str("grp = (SELECT guid FROM grp WHERE name = ?), ");
            query_params.push(group_name.to_string());
        }
        // Nothing to change (e.g. only empty fields were sent): "UPDATE user WHERE ..." would be invalid SQL.
        if query_params.is_empty() {
            return Ok(());
        }
        // remove the trailing ", " of the last assignment
        query.pop();
        query.pop();

        query.push_str(" WHERE guid = ?");

        log::debug!("query: {:?}", query);
        let mut res = sqlx::query(sqlx::AssertSqlSafe(query));
        for param in query_params {
            res = res.bind(param);
        }
        res.bind(&user_id).execute(&mut *change.tx).await?;
        change.commit(&user_id).await
    }

    pub async fn get_all_peers(&self) -> Option<Vec<Peer>> {
        let mut conn = self.pool.acquire().await.unwrap();
        let res = sqlx::query!(
            r#"
            SELECT
                p.guid,
                p.id,
                p.uuid,
                p.status,
                p.info as "info!: String",
                p.last_online as "last_online!: String",
                p."user" as "user_guid: Vec<u8>",
                p.note as "note: String",
                u.name as "user_name: String",
                g.name as "device_group_name: String"
            FROM
                peer p
            LEFT JOIN "user" u ON p."user" = u.guid
            LEFT JOIN grp g ON u.grp = g.guid
        "#
        )
        .fetch_all(&mut *conn)
        .await
        .ok()?;

        let mut peers: Vec<Peer> = Vec::new();
        for row in res {
            let uuid = guid_into_uuid(row.guid).unwrap_or("".to_string());
            let peer_info = serde_json::from_str::<utils::PeerInfo>(&row.info);
            if peer_info.is_err() {
                log::error!("get_all_peers error: {:?}", peer_info);
                return None;
            }
            let peer_info = peer_info.unwrap();
            let user = row.user_guid.and_then(guid_into_uuid).unwrap_or_default();
            peers.push(Peer {
                id: row.id,
                guid: uuid,
                info: peer_info.with_device_name(),
                last_online: row.last_online.into(),
                status: row.status as i32,
                strategy_name: "-".to_string(),
                user,
                user_name: row.user_name.unwrap_or_default(),
                device_group_name: row.device_group_name.unwrap_or_default(),
                note: row.note.unwrap_or_default(),
            });
        }
        Some(peers)
    }

    pub async fn get_groups(&self, offset: u32, page_size: u32) -> Option<Vec<Group>> {
        let mut conn = self.pool.acquire().await.unwrap();
        let res = sqlx::query!(
            r#"
            SELECT
                guid,
                team,
                name,
                note,
                created_at as "created_at!: String",
                info as "info!: String"
            FROM
                grp
            LIMIT ?
            OFFSET ?
        "#,
            page_size,
            offset
        )
        .fetch_all(&mut *conn)
        .await
        .ok()?;
        let mut groups: Vec<Group> = Vec::new();
        for row in res {
            let (access_to, accessed_from) = self.get_group_access(&row.guid).await;
            let guid = guid_into_uuid(row.guid).unwrap_or("".to_string());
            let team = guid_into_uuid(row.team).unwrap_or("".to_string());
            groups.push(Group {
                guid: guid,
                name: row.name,
                team: team,
                note: row.note,
                created_at: row.created_at.into(),
                access_to,
                accessed_from,
                info: row.info,
            });
        }
        Some(groups)
    }

    /// Delete a shared address book, all rules associated with it and all peers associated with it
    ///
    /// # Arguments
    ///
    /// * `guid` - address book uuid in string format
    ///
    /// # Returns
    ///
    /// Option<()>
    pub async fn delete_shared_address_book(&self, guid: &str) -> Option<()> {
        let mut conn = self.pool.acquire().await.unwrap();
        let ab_guid = Uuid::parse_str(guid);
        if ab_guid.is_err() {
            log::error!("delete_ab error: {:?}", ab_guid);
            return None;
        }
        let ab_guid = ab_guid.unwrap().as_bytes().to_vec();
        let res = sqlx::query!(
            r#"
            BEGIN;
            DELETE FROM ab_peer WHERE ab = ?;
            DELETE FROM ab_rule WHERE ab = ?;
            DELETE FROM ab WHERE guid = ?;
            COMMIT;
            "#,
            ab_guid,
            ab_guid,
            ab_guid
        )
        .execute(&mut *conn)
        .await;
        if res.is_err() {
            log::error!("delete_ab error: {:?}", res);
            return None;
        }
        Some(())
    }

    pub async fn get_shared_address_books(&self, user_id: UserId) -> Option<Vec<AddressBook>> {
        let mut conn = self.pool.acquire().await.unwrap();
        let res = sqlx::query!(
            r#"
            SELECT
                ab.guid,
                ab.name,
                ab.owner,
                COALESCE(MaxRule.rule, 0) as rule
            FROM
                ab
            JOIN
                (SELECT ab, MAX(rule) as rule
                FROM ab_rule
                WHERE user = ? OR grp IN (SELECT grp FROM user WHERE guid = ?)
                GROUP BY ab) as MaxRule
            ON ab.guid = MaxRule.ab
            WHERE
                personal = 0
        "#,
            user_id,
            user_id
        )
        .fetch_all(&mut *conn)
        .await
        .ok()?;
        let mut address_books: Vec<AddressBook> = Vec::new();
        for row in res {
            let access_level = row.rule as u32;
            address_books.push(AddressBook {
                ab: guid_into_uuid(row.guid).unwrap_or("".to_string()),
                name: Some(row.name),
                owner: Some(row.owner),
                rule: Some(access_level),
                ..Default::default()
            });
        }
        Some(address_books)
    }

    pub async fn get_ab_rules(&self, offset: u32, page_size: u32, ab: &str) -> Option<Vec<AbRule>> {
        let mut conn = self.pool.acquire().await.unwrap();
        let ab_guid = Uuid::parse_str(ab);
        if ab_guid.is_err() {
            log::error!("get_ab_rules error: {:?}", ab_guid);
            return None;
        }
        let ab_guid = ab_guid.unwrap().as_bytes().to_vec();
        let res = sqlx::query!(
            r#"
            SELECT
                r.guid,
                u.name as username,
                g.name as groupname,
                r.rule
            FROM
                ab_rule r
            LEFT JOIN
                user u ON u.guid = r.user
            LEFT JOIN
                grp g ON g.guid = r.grp
            WHERE
                ab = ?
        "#,
            ab_guid
        )
        .fetch_all(&mut *conn)
        .await;
        if res.is_err() {
            log::error!("get_ab_rules error: {:?}", res);
            return None;
        }
        let res = res.unwrap();
        let mut ab_rules = Vec::new();
        for row in res {
            let uuid = guid_into_uuid(row.guid).unwrap_or("".to_string());
            let ab_rule = AbRule {
                // LEFT JOINs: a rule of a user has no group, and the other way round
                user: row.username,
                group: row.groupname,
                rule: row.rule as u32,
                guid: uuid,
            };
            ab_rules.push(ab_rule);
        }
        Some(ab_rules)
    }

    pub async fn delete_ab_rule(&self, rule: &str) -> Option<()> {
        let mut conn = self.pool.acquire().await.unwrap();
        let rule_guid = Uuid::parse_str(rule);
        if rule_guid.is_err() {
            log::error!("delete_ab_rule error: {:?}", rule_guid);
            return None;
        }
        let rule_guid = rule_guid.unwrap().as_bytes().to_vec();
        let res = sqlx::query!(
            r#"
            DELETE FROM ab_rule WHERE guid = ?
        "#,
            rule_guid
        )
        .execute(&mut *conn)
        .await;
        if res.is_err() {
            log::error!("delete_ab_rule error: {:?}", res);
            return None;
        }
        Some(())
    }

    pub async fn add_ab_rule(&self, rule: AbRule) -> Option<()> {
        let mut conn = self.pool.acquire().await.unwrap();
        let rule_guid = Uuid::new_v4().as_bytes().to_vec();
        let ab_guid = Uuid::parse_str(&rule.guid);
        if ab_guid.is_err() {
            log::error!("add_ab_rule error: {:?}", ab_guid);
            return None;
        }
        let ab_guid = ab_guid.unwrap().as_bytes().to_vec();
        let user_guid = if rule.user.is_some() {
            let uuid = Uuid::parse_str(&rule.user.unwrap());
            if uuid.is_err() {
                None
            } else {
                Some(uuid.unwrap().as_bytes().to_vec())
            }
        } else {
            None
        };

        let group_guid = if rule.group.is_some() {
            let uuid = Uuid::parse_str(&rule.group.unwrap());
            if uuid.is_err() {
                None
            } else {
                Some(uuid.unwrap().as_bytes().to_vec())
            }
        } else {
            None
        };

        let res = sqlx::query!(
            r#"
            INSERT OR IGNORE INTO ab_rule (guid, ab, user, grp, rule)
                VALUES (?, ?, ?, ?, ?)
        "#,
            rule_guid,
            ab_guid,
            user_guid,
            group_guid,
            rule.rule
        )
        .execute(&mut *conn)
        .await;
        if res.is_err() {
            log::error!("add_ab_rule error: {:?}", res);
            return None;
        }
        Some(())
    }

    pub async fn get_peers_count(&self, platform: Platform) -> u32 {
        let mut conn = self.pool.acquire().await.unwrap();
        let filter = match platform {
            Platform::Windows => "windows%",
            Platform::Linux => "linux%",
            Platform::MacOS => "macos%",
            Platform::Android => "android%",
            Platform::All => "%",
            _ => "unknown%",
        };
        let res = sqlx::query!(
            r#"
            SELECT
                COUNT(*) as count
            FROM
                peer
            WHERE
                json_extract(info,'$.os') like ?
        "#,
            filter
        )
        .fetch_one(&mut *conn)
        .await
        .ok();
        if res.is_none() {
            return 0;
        }
        let res = res.unwrap();
        res.count as u32
    }

    pub async fn get_cpus_count(&self) -> Vec<CpuCount> {
        let mut conn = self.pool.acquire().await.unwrap();
        // for avoiding compiltion error you can use the following query it is included in the build.rs
        // INSERT OR IGNORE INTO peer (guid, id, uuid, pk, created_at, "user", status, note, region, strategy, info, last_online) VALUES
        //     (x'95CC7775BA37481DAD7214A4F6CE5A94', 'TESTUSER', randomblob(16), randomblob(16), '1901-01-01 12:00:00', randomblob(16), 0, '', NULL, randomblob(16), '{}', '1901-01-01 12:00:00');
        // Note: that the build.rs will not remove the peer from the database
        // for removing the peer from the database you can use the following query
        // DELETE FROM peer WHERE guid = x'95CC7775BA37481DAD7214A4F6CE5A94';
        let res = sqlx::query!(
            r#"
            SELECT 
                COALESCE(trim(json_extract(info,'$.cpu')),"unknown") as cpu, 
                COUNT(*) AS machine_count
            FROM 
                peer 
            GROUP BY 
                cpu;
        "#
        )
        .fetch_all(&mut *conn)
        .await
        .ok();
        if res.is_none() {
            return Vec::new();
        }
        let res = res.unwrap();
        let mut cpu_counts = Vec::new();
        for row in res {
            let cpu = row.cpu.unwrap_or_else(|| "unknown".to_string());
            let total = row.machine_count.unwrap_or(0) as u32;
            cpu_counts.push(CpuCount { cpu, total });
        }
        cpu_counts
    }

    /// Get a group given its guid
    ///
    /// # Arguments
    ///
    /// * `guid` - group guid in string format
    ///
    /// # Returns
    ///
    /// Option<Group>
    pub async fn get_group(&self, guid: &str) -> Option<Group> {
        let mut conn = self.pool.acquire().await.unwrap();
        let group_guid = Uuid::parse_str(guid);
        if group_guid.is_err() {
            log::error!("get_group error: {:?}", group_guid);
            return None;
        }
        let group_guid = group_guid.unwrap().as_bytes().to_vec();
        let res = sqlx::query!(
            r#"
            SELECT
                guid,
                team,
                name,
                note,
                created_at as "created_at!: String",
                info as "info!: String"
            FROM
                grp
            WHERE
                guid = ?
        "#,
            group_guid
        )
        .fetch_one(&mut *conn)
        .await;
        if res.is_err() {
            log::error!("get_group error: {:?}", res);
            return None;
        }
        let res = res.unwrap();
        let (access_to, accessed_from) = self.get_group_access(&group_guid).await;
        let guid = guid_into_uuid(res.guid).unwrap_or("".to_string());
        let team = guid_into_uuid(res.team).unwrap_or("".to_string());
        Some(Group {
            guid: guid,
            name: res.name,
            team: team,
            note: res.note,
            created_at: res.created_at.into(),
            access_to,
            accessed_from,
            info: res.info,
        })
    }

    /// Create a new group
    ///
    /// # Arguments
    ///
    /// * `name` - group name
    /// * `team` - team name ( must exist in the database )
    /// * `note` - group note
    ///
    /// # Returns
    ///
    /// Option<()>
    pub async fn create_group(&self, name: &str, team: &str, note: &str) -> Option<()> {
        let mut conn = self.pool.acquire().await.unwrap();
        let group_guid = Uuid::new_v4().as_bytes().to_vec();

        let res = sqlx::query!(
            r#"
            INSERT OR IGNORE INTO grp(guid, team, name, note, created_at, info)
                VALUES (?, (SELECT guid FROM team  WHERE name = ?) , ?, ?, current_timestamp, '{}')
        "#,
            group_guid,
            team,
            name,
            note
        )
        .execute(&mut *conn)
        .await;
        if res.is_err() {
            log::error!("create_group error: {:?}", res);
            return None;
        }
        Some(())
    }

    /// Update a group
    ///
    /// # Arguments
    ///
    /// * `guid` - uuid of the group in string format
    /// * `name` - group name
    /// * `team` - team name ( must exist in the database )
    /// * `note` - group note
    ///
    /// # Returns
    ///
    /// Option<()>
    pub async fn update_group(&self, guid: &str, name: &str, team: &str, note: &str) -> Option<()> {
        let mut conn = self.pool.acquire().await.unwrap();
        let group_guid = Uuid::parse_str(guid);
        if group_guid.is_err() {
            log::error!("update_group error: {:?}", group_guid);
            return None;
        }
        let group_guid = group_guid.unwrap().as_bytes().to_vec();

        let res = sqlx::query!(
            r#"
            UPDATE grp SET team = (SELECT guid FROM team  WHERE name = ?), name = ?, note = ?, created_at = current_timestamp
                WHERE guid = ?
        "#,
            team,
            name,
            note,
            group_guid
        )
        .execute(&mut *conn)
        .await;
        if res.is_err() {
            log::error!("update_group error: {:?}", res);
            return None;
        }
        Some(())
    }

    /// Delete a group
    ///
    /// # Arguments
    ///
    /// * `guid` - uuid of the group in string format
    ///
    /// # Returns
    ///
    /// `Ok(())` when the group is gone, otherwise why it was kept (see [`DeleteGroupError`]). A group that still
    /// has users is never deleted: they would keep a reference to a group that no longer exists.
    pub async fn delete_group(&self, guid: &str) -> Result<(), DeleteGroupError> {
        let group_guid = Uuid::parse_str(guid).map_err(|_| DeleteGroupError::NotFound)?;
        let group_guid = group_guid.as_bytes().to_vec();
        let mut conn = self.pool.acquire().await.map_err(|e| {
            log::error!("delete_group error: {:?}", e);
            DeleteGroupError::Internal
        })?;

        let exists = sqlx::query("SELECT 1 FROM grp WHERE guid = ?")
            .bind(&group_guid)
            .fetch_optional(&mut *conn)
            .await
            .map_err(|e| {
                log::error!("delete_group error: {:?}", e);
                DeleteGroupError::Internal
            })?;
        if exists.is_none() {
            return Err(DeleteGroupError::NotFound);
        }
        let members: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM user WHERE grp = ?")
            .bind(&group_guid)
            .fetch_one(&mut *conn)
            .await
            .map_err(|e| {
                log::error!("delete_group error: {:?}", e);
                DeleteGroupError::Internal
            })?;
        if members > 0 {
            return Err(DeleteGroupError::NotEmpty);
        }

        sqlx::query("DELETE FROM grp WHERE guid = ?")
            .bind(&group_guid)
            .execute(&mut *conn)
            .await
            .map_err(|e| {
                log::error!("delete_group error: {:?}", e);
                DeleteGroupError::Internal
            })?;
        // best effort: a leftover access rule between deleted groups is harmless
        let _ = sqlx::query("DELETE FROM grp_access WHERE src = ? OR dst = ?")
            .bind(&group_guid)
            .bind(&group_guid)
            .execute(&mut *conn)
            .await;
        Ok(())
    }

    /// Create a shared address book for a group with one default rule for its owner
    ///
    /// # Arguments
    ///
    /// * `name` - address book name
    /// * `owner` - group owner uuid in string format
    ///
    /// # Returns
    ///
    /// Option<String> - address book uuid
    pub async fn add_shared_address_book(&self, name: &str, owner: &str) -> Option<String> {
        let mut conn = self.pool.acquire().await.unwrap();
        let ab_guid = Uuid::new_v4().as_bytes().to_vec();
        let rule_guid = Uuid::new_v4().as_bytes().to_vec();
        let owner_guid = Uuid::parse_str(owner);
        if owner_guid.is_err() {
            log::error!("add_shared_address_book error: {:?}", owner_guid);
            return None;
        }
        let owner_guid = owner_guid.unwrap().as_bytes().to_vec();

        let res = sqlx::query!(
            r#"
            BEGIN;
            INSERT OR IGNORE INTO ab(guid, name, owner, personal, info)
                VALUES (?, ?, ?, 0, '{}');
            INSERT OR IGNORE INTO ab_rule(guid,ab,user,grp,rule) VALUES(?,?,?,NULL,3);
            COMMIT;
        "#,
            ab_guid,
            name,
            owner_guid,
            rule_guid,
            ab_guid,
            owner_guid
        )
        .execute(&mut *conn)
        .await;
        if res.is_err() {
            log::error!("add_shared_address_book error: {:?}", res);
            return None;
        }

        Some(guid_into_uuid(ab_guid)?)
    }

    /// Update a shared address book
    /// Only the name can be updated
    ///
    /// # Arguments
    ///
    /// * `guid` - address book uuid in string format
    /// * `name` - address book name
    ///
    /// # Returns
    ///
    /// Option<()>
    pub async fn update_shared_address_book(&self, guid: &str, name: &str) -> Option<()> {
        let mut conn = self.pool.acquire().await.unwrap();
        let ab_guid = Uuid::parse_str(guid);
        if ab_guid.is_err() {
            log::error!("update_shared_address_book error: {:?}", ab_guid);
            return None;
        }
        let ab_guid = ab_guid.unwrap().as_bytes().to_vec();

        let res = sqlx::query!(
            r#"
            UPDATE ab SET name = ? WHERE guid = ?
        "#,
            name,
            ab_guid
        )
        .execute(&mut *conn)
        .await;
        if res.is_err() {
            log::error!("update_shared_address_book error: {:?}", res);
            return None;
        }
        Some(())
    }

    // ---- Access control -------------------------------------------------------------------------------------------

    /// What a user may do with an address book: 0 nothing, 1 read, 2 read and write, 3 everything (rules,
    /// deletion). The owner has everything; a personal address book is for its owner only; a shared one is
    /// as open as the highest rule given to the user or to the group of the user.
    pub async fn get_ab_access(&self, user_id: &UserId, ab: &str) -> u32 {
        use sqlx::Row;
        let ab_guid = match Uuid::parse_str(ab) {
            Ok(guid) => guid.as_bytes().to_vec(),
            Err(_) => return 0,
        };
        let mut conn = self.pool.acquire().await.unwrap();
        let row = sqlx::query("SELECT owner, personal FROM ab WHERE guid = ?")
            .bind(&ab_guid)
            .fetch_optional(&mut *conn)
            .await;
        let row = match row {
            Ok(Some(row)) => row,
            _ => return 0,
        };
        let owner: Vec<u8> = row.get("owner");
        if &owner == user_id {
            return 3;
        }
        let personal: i64 = row.get("personal");
        if personal != 0 {
            return 0;
        }
        let rule: Result<Option<i64>, _> = sqlx::query_scalar(
            r#"SELECT MAX(rule) FROM ab_rule
               WHERE ab = ? AND ("user" = ? OR grp = (SELECT grp FROM "user" WHERE guid = ?))"#,
        )
        .bind(&ab_guid)
        .bind(user_id)
        .bind(user_id)
        .fetch_one(&mut *conn)
        .await;
        match rule {
            Ok(Some(rule)) => rule.clamp(0, 3) as u32,
            _ => 0,
        }
    }

    /// The groups a user may see and reach: its own, and those its group is allowed to connect to.
    pub async fn get_accessible_groups(&self, user_id: &UserId) -> Vec<Vec<u8>> {
        use sqlx::Row;
        let mut conn = self.pool.acquire().await.unwrap();
        let res = sqlx::query(
            r#"SELECT grp AS guid FROM "user" WHERE guid = ?
               UNION
               SELECT dst AS guid FROM grp_access
               WHERE src = (SELECT grp FROM "user" WHERE guid = ?)"#,
        )
        .bind(user_id)
        .bind(user_id)
        .fetch_all(&mut *conn)
        .await;
        match res {
            Ok(rows) => rows
                .iter()
                .map(|row| row.get::<Vec<u8>, _>("guid"))
                .collect(),
            Err(e) => {
                log::error!("get_accessible_groups error: {:?}", e);
                Vec::new()
            }
        }
    }

    /// The names of the groups a user may see and reach, see `get_accessible_groups`.
    pub async fn get_accessible_group_names(&self, user_id: &UserId) -> Vec<String> {
        use sqlx::Row;
        let groups = self.get_accessible_groups(user_id).await;
        let mut conn = self.pool.acquire().await.unwrap();
        let mut names = Vec::new();
        for guid in groups {
            let name = sqlx::query("SELECT name FROM grp WHERE guid = ?")
                .bind(&guid)
                .fetch_optional(&mut *conn)
                .await;
            if let Ok(Some(row)) = name {
                names.push(row.get::<String, _>("name"));
            }
        }
        names
    }

    /// The peers of the users that are in `groups`, or that are `user_id`.
    pub async fn get_peers_of_groups(
        &self,
        user_id: &UserId,
        groups: &[Vec<u8>],
    ) -> Option<Vec<Peer>> {
        use sqlx::Row;
        let marks = vec!["?"; groups.len()].join(",");
        let sql = format!(
            r#"SELECT
                   p.guid,
                   p.id,
                   p.status,
                   p.info,
                   p.last_online,
                   p."user" AS user_guid,
                   p.note,
                   u.name AS user_name,
                   g.name AS device_group_name
               FROM peer p
               LEFT JOIN "user" u ON p."user" = u.guid
               LEFT JOIN grp g ON u.grp = g.guid
               WHERE p."user" = ? OR p."user" IN (SELECT guid FROM "user" WHERE grp IN ({}))"#,
            if groups.is_empty() {
                "NULL"
            } else {
                marks.as_str()
            }
        );
        let mut query = sqlx::query(sqlx::AssertSqlSafe(sql)).bind(user_id);
        for group in groups {
            query = query.bind(group);
        }
        let mut conn = self.pool.acquire().await.unwrap();
        let rows = query.fetch_all(&mut *conn).await.ok()?;
        let mut peers = Vec::new();
        for row in rows {
            let info: String = row.get("info");
            let peer_info = match serde_json::from_str::<utils::PeerInfo>(&info) {
                Ok(peer_info) => peer_info,
                Err(e) => {
                    log::error!("get_peers_of_groups error: {:?}", e);
                    return None;
                }
            };
            let last_online: String = row.get("last_online");
            let user = row
                .get::<Option<Vec<u8>>, _>("user_guid")
                .and_then(guid_into_uuid)
                .unwrap_or_default();
            let user_name: Option<String> = row.get("user_name");
            let device_group_name: Option<String> = row.get("device_group_name");
            let note: Option<String> = row.get("note");
            peers.push(Peer {
                id: row.get("id"),
                guid: guid_into_uuid(row.get::<Vec<u8>, _>("guid")).unwrap_or_default(),
                info: peer_info.with_device_name(),
                last_online: last_online.into(),
                status: row.get::<i64, _>("status") as i32,
                strategy_name: "-".to_string(),
                user,
                user_name: user_name.unwrap_or_default(),
                device_group_name: device_group_name.unwrap_or_default(),
                note: note.unwrap_or_default(),
            });
        }
        Some(peers)
    }

    /// Remembers that `username` is logged in on the device `device_id`: the device then belongs to that user, and
    /// is shown to the users that may reach the group of that user.
    pub async fn set_peer_owner(&self, username: &str, device_id: &str) {
        if device_id.is_empty() {
            return;
        }
        let mut conn = self.pool.acquire().await.unwrap();
        let res = sqlx::query(
            r#"UPDATE peer SET "user" = (SELECT guid FROM "user" WHERE name = ?) WHERE id = ?"#,
        )
        .bind(username)
        .bind(device_id)
        .execute(&mut *conn)
        .await;
        if let Err(e) = res {
            log::error!("set_peer_owner error: {:?}", e);
        }
    }

    /// The groups a group may connect to (`outgoing`) and the groups that may connect to it (`incoming`), as uuids.
    pub async fn get_group_access(&self, guid: &[u8]) -> (Vec<String>, Vec<String>) {
        (
            self.read_group_links("SELECT dst AS guid FROM grp_access WHERE src = ?", guid)
                .await,
            self.read_group_links("SELECT src AS guid FROM grp_access WHERE dst = ?", guid)
                .await,
        )
    }

    async fn read_group_links(&self, sql: &'static str, guid: &[u8]) -> Vec<String> {
        use sqlx::Row;
        let mut conn = self.pool.acquire().await.unwrap();
        match sqlx::query(sql).bind(guid).fetch_all(&mut *conn).await {
            Ok(rows) => rows
                .iter()
                .filter_map(|row| guid_into_uuid(row.get::<Vec<u8>, _>("guid")))
                .collect(),
            Err(e) => {
                log::error!("read_group_links error: {:?}", e);
                Vec::new()
            }
        }
    }

    /// An existing group from a uuid or a name.
    pub async fn resolve_group(&self, entry: &str) -> Option<Vec<u8>> {
        use sqlx::Row;
        let mut conn = self.pool.acquire().await.unwrap();
        let row = match Uuid::parse_str(entry) {
            Ok(uuid) => {
                sqlx::query("SELECT guid FROM grp WHERE guid = ?")
                    .bind(uuid.as_bytes().to_vec())
                    .fetch_optional(&mut *conn)
                    .await
            }
            Err(_) => {
                sqlx::query("SELECT guid FROM grp WHERE name = ?")
                    .bind(entry)
                    .fetch_optional(&mut *conn)
                    .await
            }
        };
        row.ok().flatten().map(|row| row.get::<Vec<u8>, _>("guid"))
    }

    /// Replaces the access of a group: the groups it may connect to and the groups that may connect to it.
    /// Entries are uuids or names of existing groups; the others, and the group itself, are ignored.
    pub async fn set_group_access(
        &self,
        guid: &[u8],
        outgoing: &[String],
        incoming: &[String],
    ) -> Option<()> {
        let mut dst_guids = Vec::new();
        for entry in outgoing {
            if let Some(found) = self.resolve_group(entry).await {
                if found != guid {
                    dst_guids.push(found);
                }
            }
        }
        let mut src_guids = Vec::new();
        for entry in incoming {
            if let Some(found) = self.resolve_group(entry).await {
                if found != guid {
                    src_guids.push(found);
                }
            }
        }
        let mut tx = self.pool.begin().await.ok()?;
        sqlx::query("DELETE FROM grp_access WHERE src = ? OR dst = ?")
            .bind(guid)
            .bind(guid)
            .execute(&mut *tx)
            .await
            .ok()?;
        for dst in dst_guids {
            sqlx::query("INSERT OR IGNORE INTO grp_access (src, dst) VALUES (?, ?)")
                .bind(guid)
                .bind(dst)
                .execute(&mut *tx)
                .await
                .ok()?;
        }
        for src in src_guids {
            sqlx::query("INSERT OR IGNORE INTO grp_access (src, dst) VALUES (?, ?)")
                .bind(src)
                .bind(guid)
                .execute(&mut *tx)
                .await
                .ok()?;
        }
        tx.commit().await.ok()?;
        Some(())
    }
}
