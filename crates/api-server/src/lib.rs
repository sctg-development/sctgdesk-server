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
mod api;
mod backup;
mod extended_json;
mod extended_request;

use std::collections::HashMap;
use std::env;
use std::io::{Cursor, Read};
use std::path::PathBuf;
use std::sync::Arc;

use api::{ActionResponse, UnauthorizedError};
use extended_json::ExtendedJson;
use extended_request::ExtendedRequest;
use oauth2::oauth_provider::OAuthProvider;
use oauth2::oauth_provider::OAuthProviderFactory;
use rocket::fairing::{Fairing, Info, Kind};
use rocket::form::validate::Len;
use rocket::http::{ContentType, Header, Status};
use rocket::response::{Redirect, Responder};
use rocket::{async_trait, delete, options, put, routes, uri};
use rocket::{Request, Response};

use s3software::extract_version;
use s3software::get_software_download_page;
use s3software::{get_latest_signed_release_url, get_s3_config_file};

use state::{self};

#[cfg(feature = "ui")]
use ui;
use utils::guid_into_uuid;
use utils::AbProfile;
use utils::AbRule;
use utils::AbRuleAddRequest;
use utils::AbRuleDeleteRequest;
use utils::AbRulesResponse;
use utils::AbSharedAddRequest;
use utils::AbSharedNameRequest;
use utils::AddGoupRequest;
use utils::CpuCount;
use utils::PeersCountResponse;
use utils::Platform;
use utils::UpdateGoupRequest;
use utils::{
    self, get_host::get_host, AbPeer, AbPeersResponse, AbPersonal, AbSettingsResponse,
    AbSharedProfilesResponse, AbTag, BearerAuthToken, OidcAuthRequest, OidcAuthUrl, OidcResponse,
    OidcState, OidcUser, OidcUserInfo, OidcUserStatus,
};
use utils::{
    AuditConnDeleteRequest, AuditConnDeleteResponse, ChangePasswordRequest, ClientConfigResponse,
    ConfigCheckItem, ConfigCheckResponse, ConfigFileRequest, ConfigFileResponse, ConfigValidation,
    ErrorBody, UserProfile, UserProfileUpdate, WebClientResponse,
};
use utils::{AuditConnEvent, AuditConnList, AuditNoteRequest};
use utils::{DeviceGroupPayload, DeviceGroupsResponse};

use base64::prelude::{Engine as _, BASE64_STANDARD};
use rocket::{
    self, figment::Figment, get, post, response::status, serde::json::Json, Build, Rocket, State,
};
pub use state::{signed_in, ApiState, UserPasswordInfo};
use utils::{
    include_png_as_base64, unwrap_or_return, uuid_into_guid, AbTagRenameRequest, AddUserRequest,
    AddressBook, DeleteUserRequest, EnableUserRequest, GroupsResponse, OidcSettingsResponse,
    PeersResponse, SoftwareResponse, SoftwareVersionResponse, UpdateUserRequest, UserList,
};
use utils::{
    AbGetResponse, AbRequest, AuditRequest, CurrentUserRequest, CurrentUserResponse,
    HeartbeatRequest, LoginReply, LoginRequest, LogoutReply, UserInfo, UsersResponse,
};

type AuthenticatedUser = state::AuthenticatedUser<BearerAuthToken>;
type AuthenticatedAdmin = state::AuthenticatedAdmin<BearerAuthToken>;

use rocket_okapi::{openapi, openapi_get_routes, rapidoc::*, settings::UrlObject};
use uuid::Uuid;

use include_dir::{include_dir, Dir};

pub struct CORS;

#[rocket::async_trait]
impl Fairing for CORS {
    fn info(&self) -> Info {
        Info {
            name: "Add CORS headers to responses",
            kind: Kind::Response,
        }
    }

    async fn on_response<'r>(&self, _request: &'r Request<'_>, response: &mut Response<'r>) {
        response.set_header(Header::new("Access-Control-Allow-Origin", "*"));
        response.set_header(Header::new(
            "Access-Control-Allow-Methods",
            "POST, GET, PUT, DELETE, OPTIONS",
        ));
        response.set_header(Header::new("Access-Control-Allow-Headers", "*"));
        response.set_header(Header::new("Access-Control-Allow-Credentials", "true"));
    }
}

/// # Answers to OPTIONS requests
#[openapi(tag = "Cors")]
#[options("/<_path..>")]
async fn options(_path: PathBuf) -> Result<(), std::io::Error> {
    Ok(())
}

pub async fn build_rocket(figment: Figment) -> Rocket<Build> {
    let state = ApiState::new_with_db("db_v2.sqlite3").await;
    s3software::warn_if_published_secret();

    let rocket = rocket::custom(figment)
        .attach(CORS)
        .mount(
            "/",
            openapi_get_routes![
                options,
                login,
                audit_conn,
                audit_conn_active,
                audit_note,
                audit_conn_list,
                audit_conn_delete,
                peer_delete,
                config_file_get,
                config_file_validate,
                config_file_check,
                config_file_save,
                user_profile_get,
                user_profile_put,
                user_password_put,
                webclient,
                client_config,
                backup_download,
                login_options,
                ab_get,
                ab_post,
                ab,
                current_user,
                audit,
                logout,
                heartbeat,
                sysinfo,
                groups,
                group_get,
                group_add,
                group_delete,
                group_update,
                users,
                users_client,
                user_add,
                user_delete,
                user_enable,
                user_update,
                peers,
                peers_count,
                peers_cpus,
                strategies,
                oidc_auth,
                oidc_state,
                oidc_callback,
                oidc_add,
                oidc_get,
                ab_peer_add,
                ab_peer_update,
                ab_peer_delete,
                ab_peers,
                ab_personal,
                ab_tags,
                ab_tag_add,
                ab_tag_update,
                ab_tag_rename,
                ab_tag_delete,
                ab_shared,
                ab_shared_add,
                ab_shared_delete,
                ab_shared_name,
                ab_settings,
                ab_rules,
                ab_rule_add,
                ab_rule_delete,
                software,
                software_version,
                software_releases_latest,
                software_version_latest,
                software_download,
                software_download_client,
                device_group_accessible,
                software_releases_tag,
                webconsole_index,
                webconsole_index_html,
                // webconsole_assets,
            ],
        )
        .mount("/",routes![
            livez,
            readyz,
            favicon,
            webconsole_vue,
            openapi_snippet,
        ])
        .mount(
            "/api/doc/",
            make_rapidoc(&RapiDocConfig {
                title: Some("SCTGDesk API Doc".to_owned()),
                custom_html: Some(include_str!("../../../web/rapidoc/index.html").to_owned()),
                slots: SlotsConfig{
                    logo: Some(include_png_as_base64!("../assets/logo.png")),
                    footer: Some(r#"© 2024 <a style="color: #ffffff; text-decoration: none;" href='https://sctg.eu.org/'>SCTG</a>. All rights reserved. <a style="color: #ffffff; text-decoration: none;" href="https://github.com/sctg-development/sctgdesk-server">sctgdesk-server <svg style="height:1.25em" xmlns="http://www.w3.org/2000/svg" viewBox="0 0 496 512"><path d="M165.9 397.4c0 2-2.3 3.6-5.2 3.6-3.3 .3-5.6-1.3-5.6-3.6 0-2 2.3-3.6 5.2-3.6 3-.3 5.6 1.3 5.6 3.6zm-31.1-4.5c-.7 2 1.3 4.3 4.3 4.9 2.6 1 5.6 0 6.2-2s-1.3-4.3-4.3-5.2c-2.6-.7-5.5 .3-6.2 2.3zm44.2-1.7c-2.9 .7-4.9 2.6-4.6 4.9 .3 2 2.9 3.3 5.9 2.6 2.9-.7 4.9-2.6 4.6-4.6-.3-1.9-3-3.2-5.9-2.9zM244.8 8C106.1 8 0 113.3 0 252c0 110.9 69.8 205.8 169.5 239.2 12.8 2.3 17.3-5.6 17.3-12.1 0-6.2-.3-40.4-.3-61.4 0 0-70 15-84.7-29.8 0 0-11.4-29.1-27.8-36.6 0 0-22.9-15.7 1.6-15.4 0 0 24.9 2 38.6 25.8 21.9 38.6 58.6 27.5 72.9 20.9 2.3-16 8.8-27.1 16-33.7-55.9-6.2-112.3-14.3-112.3-110.5 0-27.5 7.6-41.3 23.6-58.9-2.6-6.5-11.1-33.3 2.6-67.9 20.9-6.5 69 27 69 27 20-5.6 41.5-8.5 62.8-8.5s42.8 2.9 62.8 8.5c0 0 48.1-33.6 69-27 13.7 34.7 5.2 61.4 2.6 67.9 16 17.7 25.8 31.5 25.8 58.9 0 96.5-58.9 104.2-114.8 110.5 9.2 7.9 17 22.9 17 46.4 0 33.7-.3 75.4-.3 83.6 0 6.5 4.6 14.4 17.3 12.1C428.2 457.8 496 362.9 496 252 496 113.3 383.5 8 244.8 8zM97.2 352.9c-1.3 1-1 3.3 .7 5.2 1.6 1.6 3.9 2.3 5.2 1 1.3-1 1-3.3-.7-5.2-1.6-1.6-3.9-2.3-5.2-1zm-10.8-8.1c-.7 1.3 .3 2.9 2.3 3.9 1.6 1 3.6 .7 4.3-.7 .7-1.3-.3-2.9-2.3-3.9-2-.6-3.6-.3-4.3 .7zm32.4 35.6c-1.6 1.3-1 4.3 1.3 6.2 2.3 2.3 5.2 2.6 6.5 1 1.3-1.3 .7-4.3-1.3-6.2-2.2-2.3-5.2-2.6-6.5-1zm-11.4-14.7c-1.6 1-1.6 3.6 0 5.9 1.6 2.3 4.3 3.3 5.6 2.3 1.6-1.3 1.6-3.9 0-6.2-1.4-2.3-4-3.3-5.6-2z"/></svg></a>"#.to_owned()),
                    ..Default::default()
                },
                general: GeneralConfig {
                    spec_urls: vec![UrlObject::new("General", "../../openapi.json")],
                    ..Default::default()
                },
                hide_show: HideShowConfig {
                    allow_spec_url_load: false,
                    allow_spec_file_load: false,
                    allow_spec_file_download: true,
                    show_curl_before_try: true,
                    ..Default::default()
                },
                ..Default::default()
            }),
        )
        .manage(state);

    #[cfg(feature = "ui")]
    {
        rocket = ui::update_rocket(rocket);
    }

    rocket
}

/// # User Login
///
/// This function is an API endpoint that allows a user to log in without oauth.
/// It is tagged with "login" for OpenAPI documentation. <br>
///
/// ## Parameters
///
/// - `request`: The request data, which includes the user's username and password.  <br>
///
/// ## Returns
///
/// If successful, this function returns a `Json<LoginReply>` object, which includes the user's information and access token.  <br>
/// If the user is not authorized, this function returns a `status::Unauthorized` error.  <br>
///
/// ## Errors
///
/// This function will return an error if the user is not authorized or if the system is in maintenance mode.
#[openapi(tag = "login")]
#[post("/api/login", format = "application/json", data = "<request>")]
async fn login(
    state: &State<ApiState>,
    request: Json<LoginRequest>,
) -> Result<Json<LoginReply>, UnauthorizedError> {
    let status_forbidden = || UnauthorizedError("Wrong username or password".to_string());

    let user_password_info = UserPasswordInfo::from_password(request.password.as_str());
    let (user, access_token) = state
        .user_login(&request.username, user_password_info, false)
        .await
        .ok_or_else(status_forbidden)?;

    let reply = LoginReply {
        response_type: "access_token".to_string(),
        user: user,
        access_token,
    };

    // never the request: it holds the password
    log::debug!("login: {:?} on {:?}", request.username, request.id);
    state
        .record_device_login(&request.username, &request.id)
        .await;

    state.check_maintenance().await;

    Ok(Json(reply))
}

/// # Get the User's Legacy Address Book
///
/// This function is an API endpoint that allows an authenticated user to retrieve their legacy address book. <br>
/// The Legacy Address Book is the address book that was used in the previous version of SCTGDesk. <br>
/// Rustdesk client uses the legacy address book if it cannot find the new one <br>
/// It is tagged with "address book legacy" for OpenAPI documentation.
///
/// ## Parameters
///
/// - none
///
/// ## Returns
///
/// If successful, this function returns a `Json<AbGetResponse>` object, which includes the legacy address book information.  <br>
/// If the user is not authorized, this function returns a `status::Unauthorized` error.  <br>
///
/// ## Errors
///
/// This function will return an error if the user is not authorized.
///
/// The answer to a request that the user is not allowed to make: 403, not 401, which clients take for an ended session.
fn forbidden() -> status::Custom<()> {
    status::Custom(Status::Forbidden, ())
}

#[openapi(tag = "address book legacy")]
#[get("/api/ab", format = "application/json")]
async fn ab_get(
    state: &State<ApiState>,
    user: AuthenticatedUser,
) -> Result<Json<AbGetResponse>, status::Unauthorized<()>> {
    ab_get_handler(state, user).await
}

/// # Get the User's Address Book
///
/// This function is an API endpoint that allows an authenticated user to retrieve their address book.
/// It is tagged with "address book" for OpenAPI documentation.
///
/// ## Parameters
///
/// - none
///
/// ## Returns
///
/// If successful, this function returns a `Json<AbGetResponse>` object, which includes the address book information.  <br>
/// If the user is not authorized, this function returns a `status::Unauthorized` error.  <br>
///
/// ## Errors
///
/// This function will return an error if the user is not authorized.
///
/// # Example
///
/// POST /api/ab/get
#[openapi(tag = "address book")]
#[post("/api/ab/get", format = "application/json")]
async fn ab_post(
    state: &State<ApiState>,
    user: AuthenticatedUser,
) -> Result<Json<AbGetResponse>, status::Unauthorized<()>> {
    ab_get_handler(state, user).await
}

/// Common handler for the user's address book
///
/// # Arguments
///
/// * `state` - The API state
/// * `user` - The authenticated user supplied via a Bearer token
///
/// # Returns
///
/// The user's address book in JSON format
async fn ab_get_handler(
    state: &State<ApiState>,
    user: AuthenticatedUser,
) -> Result<Json<AbGetResponse>, status::Unauthorized<()>> {
    log::debug!("ab get");

    // Get the user's address book from the state
    let abi = state
        .get_user_address_book(user.info.user_id)
        .await
        .unwrap_or_else(|| AddressBook::empty());

    let error = if abi.ab.is_empty() { Some(true) } else { None };
    // Create the reply with the address book and a timestamp
    let reply = AbGetResponse {
        error: error,
        updated_at: if error.is_some() {
            Some("now".to_string())
        } else {
            None
        },
        data: abi.ab,
    };

    // Check if the server is in maintenance mode
    state.check_maintenance().await;

    // Return the reply as JSON
    Ok(Json(reply))
}

/// Set the user's address book
#[openapi(tag = "address book legacy")]
#[post("/api/ab", format = "application/json", data = "<request>")]
async fn ab(
    state: &State<ApiState>,
    user: AuthenticatedUser,
    request: Json<AbRequest>,
) -> Result<(), status::Unauthorized<()>> {
    let ab = request.data.clone();

    // not its content: an address book holds passwords of devices
    log::debug!("new ab: {} bytes", ab.len());

    let ab = AddressBook {
        ab,
        ..Default::default()
    };

    let _ = unwrap_or_return!(state
        .set_user_address_book(user.info.user_id, ab)
        .await
        .ok_or(Err(status::Unauthorized::<()>(()))));

    state.check_maintenance().await;

    Ok(())
}

/// # Get the Current User
///
/// This function is an API endpoint that allows an authenticated user to retrieve their current user information.
/// It is tagged with "user" for OpenAPI documentation.
///
/// ## Parameters
///
/// - `request`: The request data, which includes the current user information.  <br>
///
/// ## Returns
///
/// If successful, this function returns a `Json<CurrentUserResponse>` object, which includes the current user information.  <br>
/// If the user is not authorized, this function returns a `status::Unauthorized` error.  <br>
///
/// ## Errors
///
/// This function will return an error if the system is in maintenance mode, or if the user is not authorized.
#[openapi(tag = "user")]
#[post("/api/currentUser", format = "application/json", data = "<request>")]
async fn current_user(
    state: &State<ApiState>,
    user: AuthenticatedUser,
    request: Json<CurrentUserRequest>,
) -> Result<Json<CurrentUserResponse>, status::Unauthorized<()>> {
    log::debug!("current_user request of the device {:?}", request.id);

    let username = unwrap_or_return!(state
        .get_current_user_name(&user.info)
        .await
        .ok_or(Err(status::Unauthorized::<()>(()))));

    let reply = CurrentUserResponse {
        data: UserInfo {
            name: username,
            ..Default::default()
        },
    };

    log::debug!("current_user reply: {:?}", reply);
    Ok(Json(reply))
}

/// Audit
#[openapi(tag = "todo")]
#[post("/api/audit", format = "application/json", data = "<request>")]
async fn audit(state: &State<ApiState>, request: Json<AuditRequest>) {
    log::debug!("audit: {:?}", request);
    state.check_maintenance().await;
}

/// # Log the User Out
///
/// This function is an API endpoint that allows an authenticated user to log out.
/// It is tagged with "login" for OpenAPI documentation.
///
/// ## Parameters
///
/// - `request`: The request data, which includes the current user information.  <br>
///
/// ## Returns
///
/// If successful, this function returns a `Json<LogoutReply>` object, which includes a success message.  <br>
/// If the user is not authorized, this function returns a `status::Unauthorized` error.  <br>
///
/// ## Errors
///
/// This function will return an error if the system is in maintenance mode, or if the user is not authorized.
///
/// # Connection events, posted by the devices
///
/// The RustDesk clients post here, from the device that is controlled, when a connection opens, when its
/// authentication is known (who controls, and how) and when it closes; the controlling client may also post
/// the note of the session. The post is not authenticated (the clients do not send a token): events of devices
/// that did not register with the server are dropped, and a retried post (same `nonce`) is applied once.
#[openapi(tag = "audit")]
#[post("/api/audit/conn", format = "application/json", data = "<request>")]
async fn audit_conn(state: &State<ApiState>, request: Json<AuditConnEvent>) {
    log::debug!("audit conn: {:?}", request);
    state.audit_conn_event(&request).await;
    state.check_maintenance().await;
}

/// # The guid of the record of a session
///
/// The controlling client asks for it to set the note at the end of the connection (`PUT /api/audit`). Answers
/// `null` until the device has posted the connection. The record becomes the user's: the user then sees it in
/// its own history and may set its note.
#[openapi(tag = "audit")]
#[get("/api/audit/conn/active?<id>&<session_id>&<conn_type>")]
async fn audit_conn_active(
    state: &State<ApiState>,
    user: AuthenticatedUser,
    id: &str,
    session_id: &str,
    #[allow(unused_variables)] conn_type: Option<u32>,
) -> Json<Option<String>> {
    Json(
        state
            .audit_conn_active_guid(&user.info.user_id, id, session_id)
            .await,
    )
}

/// # Purge the history of the connections
///
/// Administrators only. Deletes the listed records (`guids`), or every record when `all` is true.
#[openapi(tag = "audit")]
#[delete("/api/audit/conn", format = "application/json", data = "<request>")]
async fn audit_conn_delete(
    state: &State<ApiState>,
    user: AuthenticatedUser,
    request: Json<AuditConnDeleteRequest>,
) -> Result<Json<AuditConnDeleteResponse>, status::Custom<()>> {
    if !state
        .is_current_user_admin(&user.info)
        .await
        .unwrap_or(false)
    {
        return Err(forbidden());
    }
    let deleted = state.audit_conn_delete(&request.guids, request.all).await;
    Ok(Json(AuditConnDeleteResponse { deleted }))
}

/// # Delete a device
///
/// Administrators only. Removes the device `id` from the list of devices. The address books and the history
/// of connections are left alone, and a device that is still running registers itself again at its next
/// heartbeat. Answers 404 when no device has this id.
#[openapi(tag = "peer")]
// no `format`: Rocket checks the Content-Type of a DELETE, and a browser sends none when there is no body
#[delete("/api/peers/<id>")]
async fn peer_delete(
    state: &State<ApiState>,
    user: AuthenticatedUser,
    id: &str,
) -> Result<Json<serde_json::Value>, status::Custom<()>> {
    if !state
        .is_current_user_admin(&user.info)
        .await
        .unwrap_or(false)
    {
        return Err(forbidden());
    }
    match state.delete_peer(id).await {
        Some(0) => Err(status::Custom(Status::NotFound, ())),
        Some(_) => Ok(Json(serde_json::json!({ "ok": true }))),
        None => Err(status::Custom(Status::InternalServerError, ())),
    }
}

/// Where the editable configuration file `name` lives, and the text to show when it does not exist yet.
/// `None` for a name that is not editable: only these two files are, never an arbitrary path.
fn config_file_target(name: &str) -> Option<(PathBuf, &'static str)> {
    match name {
        "s3" => Some((
            PathBuf::from(
                env::var("S3CONFIG_FILE").unwrap_or_else(|_| "s3config.toml".to_string()),
            ),
            s3software::CONFIG_TEMPLATE,
        )),
        "oauth2" => Some((
            PathBuf::from(oauth2::get_providers_config_file()),
            oauth2::CONFIG_TEMPLATE,
        )),
        _ => None,
    }
}

/// Runs the validator of the file `name` and wraps its answer.
fn validate_config_content(name: &str, content: &str) -> ConfigValidation {
    let (errors, warnings) = match name {
        "s3" => s3software::validate_config_toml(content),
        _ => oauth2::validate_config_toml(content),
    };
    ConfigValidation {
        valid: errors.is_empty(),
        errors,
        warnings,
    }
}

/// The body of a refusal of the settings endpoints, in the shape of a validation so the console has one
/// thing to display.
fn config_refusal(status: Status, message: &str) -> status::Custom<Json<ConfigValidation>> {
    status::Custom(
        status,
        Json(ConfigValidation {
            valid: false,
            errors: vec![message.to_string()],
            warnings: vec![],
        }),
    )
}

/// Checks the user is an administrator and the file name is editable.
async fn config_file_guard(
    state: &State<ApiState>,
    user: &AuthenticatedUser,
    name: &str,
) -> Result<(PathBuf, &'static str), status::Custom<Json<ConfigValidation>>> {
    if !state
        .is_current_user_admin(&user.info)
        .await
        .unwrap_or(false)
    {
        return Err(config_refusal(Status::Forbidden, "Administrators only."));
    }
    config_file_target(name)
        .ok_or_else(|| config_refusal(Status::NotFound, "Unknown configuration file."))
}

/// # Read a configuration file
///
/// Administrators only. `name` is `s3` or `oauth2`. The raw TOML is returned (secrets included: the
/// administrator is the one who edits them). A missing file gives `exists: false` and a commented template.
#[openapi(tag = "settings")]
#[get("/api/settings/config/<name>", format = "application/json")]
async fn config_file_get(
    state: &State<ApiState>,
    user: AuthenticatedUser,
    name: &str,
) -> Result<Json<ConfigFileResponse>, status::Custom<Json<ConfigValidation>>> {
    let (path, template) = config_file_guard(state, &user, name).await?;
    let (exists, content) = match std::fs::read_to_string(&path) {
        Ok(c) => (true, c),
        Err(_) => (false, template.to_string()),
    };
    Ok(Json(ConfigFileResponse {
        name: name.to_string(),
        path: path.display().to_string(),
        exists,
        content,
    }))
}

/// # Validate a configuration file without saving it
///
/// Administrators only. Parses the text and checks the values (no network access).
#[openapi(tag = "settings")]
#[post(
    "/api/settings/config/<name>/validate",
    format = "application/json",
    data = "<request>"
)]
async fn config_file_validate(
    state: &State<ApiState>,
    user: AuthenticatedUser,
    name: &str,
    request: Json<ConfigFileRequest>,
) -> Result<Json<ConfigValidation>, status::Custom<Json<ConfigValidation>>> {
    config_file_guard(state, &user, name).await?;
    Ok(Json(validate_config_content(name, &request.content)))
}

/// # Check a configuration file against the real services
///
/// Administrators only. Unlike `validate` this talks to the network, with the values of the text (saved or
/// not): for `s3`, the connection and the presence of each download file; for `oauth2`, whether each provider
/// recognises the application (`app_id` / `app_secret`) and its authorization page answers. It is slow (up to
/// a few seconds per provider or file), hence a separate endpoint. A real sign-in needs a person and is tested
/// from the console with the login flow.
#[openapi(tag = "settings")]
#[post(
    "/api/settings/config/<name>/check",
    format = "application/json",
    data = "<request>"
)]
async fn config_file_check(
    state: &State<ApiState>,
    user: AuthenticatedUser,
    name: &str,
    request: ExtendedJson<ConfigFileRequest>,
) -> Result<Json<ConfigCheckResponse>, status::Custom<Json<ConfigValidation>>> {
    config_file_guard(state, &user, name).await?;
    // the redirect URI the server really gives to the providers (see `oidc_auth`)
    let callback_url = format!("{}/api/oidc/callback", get_host(request.headers()));
    let content = request.data.content;
    let checks: Vec<(String, &str, String)> = if name == "s3" {
        s3software::check_live(&content)
            .await
            .into_iter()
            .map(|c| (c.target, c.level, c.message))
            .collect()
    } else {
        oauth2::check_live(&content, &callback_url)
            .await
            .into_iter()
            .map(|c| (c.target, c.level, c.message))
            .collect()
    };
    Ok(Json(ConfigCheckResponse {
        checks: checks
            .into_iter()
            .map(|(target, level, message)| ConfigCheckItem {
                target,
                level: level.to_string(),
                message,
            })
            .collect(),
    }))
}

/// # Save a configuration file
///
/// Administrators only. The text is validated first (HTTP 422 with the validation if it is not valid). It is
/// then written atomically (temporary file, then rename), the previous file is kept as `<file>.bak`, and the
/// cached OAuth2 providers are dropped so the change applies without a restart.
#[openapi(tag = "settings")]
#[put(
    "/api/settings/config/<name>",
    format = "application/json",
    data = "<request>"
)]
async fn config_file_save(
    state: &State<ApiState>,
    user: AuthenticatedUser,
    name: &str,
    request: Json<ConfigFileRequest>,
) -> Result<Json<ConfigValidation>, status::Custom<Json<ConfigValidation>>> {
    let (path, _) = config_file_guard(state, &user, name).await?;
    let validation = validate_config_content(name, &request.content);
    if !validation.valid {
        return Err(status::Custom(
            Status::UnprocessableEntity,
            Json(validation),
        ));
    }
    write_config_atomically(&path, &request.content).map_err(|e| {
        log::error!("cannot write {}: {}", path.display(), e);
        config_refusal(
            Status::InternalServerError,
            "The file could not be written.",
        )
    })?;
    if name == "oauth2" {
        state.invalidate_oauth2_config().await;
    }
    Ok(Json(validation))
}

/// Writes `content` to `path` so a crash never leaves a half-written file: the text goes to a sibling
/// temporary file which then replaces `path` with a rename (atomic on one filesystem). The previous file is
/// copied to `<path>.bak` first, and its permissions are kept (the files hold secrets).
fn write_config_atomically(path: &std::path::Path, content: &str) -> std::io::Result<()> {
    let sibling = |suffix: &str| {
        let mut os = path.as_os_str().to_owned();
        os.push(suffix);
        PathBuf::from(os)
    };
    if path.exists() {
        std::fs::copy(path, sibling(".bak"))?;
    }
    let tmp = sibling(".tmp");
    std::fs::write(&tmp, content)?;
    if let Ok(meta) = std::fs::metadata(path) {
        std::fs::set_permissions(&tmp, meta.permissions())?;
    }
    std::fs::rename(&tmp, path)
}

/// Maps a [`state::ProfileError`] to its HTTP status and a message.
fn profile_error(e: state::ProfileError) -> status::Custom<Json<ErrorBody>> {
    use state::ProfileError::*;
    let (status, error) = match e {
        Invalid(m) => (Status::BadRequest, m),
        TooLarge => (
            Status::PayloadTooLarge,
            "The avatar is too large.".to_string(),
        ),
        WrongPassword => (
            Status::Forbidden,
            "The current password is wrong.".to_string(),
        ),
        Internal => (Status::InternalServerError, "Internal error.".to_string()),
    };
    status::Custom(status, Json(ErrorBody { error }))
}

/// # The profile of the current user
///
/// Name, email, rights, avatar (a data URL) and language.
#[openapi(tag = "user")]
#[get("/api/user/profile", format = "application/json")]
async fn user_profile_get(
    state: &State<ApiState>,
    user: AuthenticatedUser,
) -> Result<Json<UserProfile>, status::Custom<Json<ErrorBody>>> {
    state
        .user_profile(&user.info.user_id)
        .await
        .map(Json)
        .ok_or_else(|| profile_error(state::ProfileError::Internal))
}

/// # Update the profile of the current user
///
/// A missing field is left unchanged; `avatar: null` removes the avatar. The avatar must be a png, jpeg, webp
/// or gif data URL of at most 256 KiB once decoded (413 otherwise).
#[openapi(tag = "user")]
#[put("/api/user/profile", format = "application/json", data = "<request>")]
async fn user_profile_put(
    state: &State<ApiState>,
    user: AuthenticatedUser,
    request: Json<UserProfileUpdate>,
) -> Result<Json<UserProfile>, status::Custom<Json<ErrorBody>>> {
    state
        .user_profile_update(&user.info.user_id, request.0)
        .await
        .map(Json)
        .map_err(profile_error)
}

/// # Change the password of the current user
///
/// The current password is checked (403 if wrong); the new one must have at least 8 characters (400).
#[openapi(tag = "user")]
#[put("/api/user/password", format = "application/json", data = "<request>")]
async fn user_password_put(
    state: &State<ApiState>,
    user: AuthenticatedUser,
    request: Json<ChangePasswordRequest>,
) -> Result<Json<serde_json::Value>, status::Custom<Json<ErrorBody>>> {
    state
        .user_change_password(
            &user.info.user_id,
            request.current_password.as_deref(),
            &request.new_password,
        )
        .await
        .map(|_| Json(serde_json::json!({ "ok": true })))
        .map_err(profile_error)
}

/// # Where the web client is
///
/// Public. The URL of the web client the console opens to control a device (`WEB_CLIENT_URL`), or `null`
/// when none is configured. `login_required` tells the web client that hbbs refuses signed-out users
/// (`--logged-in-only`).
#[openapi(tag = "webconsole")]
#[get("/api/webclient", format = "application/json")]
async fn webclient() -> Json<WebClientResponse> {
    let url = env::var("WEB_CLIENT_URL")
        .ok()
        .map(|u| u.trim().to_string())
        .filter(|u| is_valid_web_client_url(u));
    Json(WebClientResponse {
        url,
        login_required: logged_in_only(),
    })
}

/// hbbs runs with `--logged-in-only` (or `LOGGED_IN_ONLY=Y`): it refuses to connect a user who is not signed in.
fn logged_in_only() -> bool {
    env::var("LOGGED_IN_ONLY")
        .unwrap_or_default()
        .eq_ignore_ascii_case("Y")
}

/// Tells whether `WEB_CLIENT_URL` can be handed to the console.
///
/// The console opens this address in the browser and appends the session token to it, so anything but an
/// `http(s)` URL with a host is refused: a `javascript:` URL would run in the console's origin, and a
/// malformed value would only give a broken button. The placeholders (`{id}`, `{token}`, `{user}`) are
/// replaced by a neutral word first because `{` and `}` are not valid in the host part of a URL.
///
/// # Parameters
/// * `value` - the trimmed value of the environment variable.
///
/// # Returns
/// `true` when the value is an `http` or `https` URL with a non-empty host.
fn is_valid_web_client_url(value: &str) -> bool {
    let probe = value
        .replace("{id}", "id")
        .replace("{token}", "token")
        .replace("{user}", "user");
    match url::Url::parse(&probe) {
        Ok(parsed) => {
            matches!(parsed.scheme(), "http" | "https")
                && parsed.host_str().is_some_and(|h| !h.is_empty())
        }
        Err(_) => false,
    }
}

/// # What a RustDesk client needs to use this server
///
/// Signed-in users. The ID server, the relay server, the address of this API server and the public key of
/// the server, plus the same four values encoded the way the clients import them: with "Import server
/// config" in the network settings, with `rustdesk --config <value>`, or in the name of the Windows
/// installer (`rustdesk-licensed-<value>.exe`). Nothing secret is returned: the key is the public one that
/// every client already has.
///
/// The ID server is taken from the first relay server given to hbbs (`-r`), so hbbs must be started with
/// the public address of the server for `id_server` and `config` to be set.
///
/// `download_page` is the only value taken from `s3config.toml`, which also holds the S3 credentials.
#[openapi(tag = "webconsole")]
#[get("/api/client-config", format = "application/json")]
async fn client_config(
    _user: AuthenticatedUser,
    request: ExtendedRequest,
) -> Json<ClientConfigResponse> {
    let relay_server = first_relay_server();
    let id_server = relay_server
        .as_deref()
        .map(|relay| id_server_address(relay, &env::var("PORT").unwrap_or_default()));
    let api_server = get_host(request.headers);
    let key = server_public_key();
    let config = match (&id_server, &key) {
        (Some(host), Some(key)) => Some(client_config_string(
            host,
            relay_server.as_deref().unwrap_or(host),
            &api_server,
            key,
        )),
        _ => None,
    };
    Json(ClientConfigResponse {
        id_server,
        relay_server,
        api_server,
        key,
        config,
        client_version: latest_official_client_version().await,
        download_page: get_software_download_page()
            .await
            .ok()
            .and_then(|page| custom_download_page(&page)),
        logged_in_only: logged_in_only(),
    })
}

/// `Page` of `s3config.toml` when the administrator has set a page of their own, `None` when it is empty or
/// still the default. The console makes a link of it, so anything but an `http(s)` URL with a host is refused:
/// the file can be edited by hand, without the validation of the settings page.
fn custom_download_page(page: &str) -> Option<String> {
    const DEFAULT_PAGE: &str = "https://github.com/rustdesk/rustdesk/releases/latest";
    let page = page.trim();
    if page.trim_end_matches('/') == DEFAULT_PAGE {
        return None;
    }
    let url = url::Url::parse(page).ok()?;
    (matches!(url.scheme(), "http" | "https") && url.host_str().is_some_and(|h| !h.is_empty()))
        .then(|| url.to_string())
}

/// The first relay server given to hbbs (`-r` / `--relay-servers`, or `RELAY` in the environment).
fn first_relay_server() -> Option<String> {
    ["RELAY-SERVERS", "RELAY"].iter().find_map(|name| {
        env::var(name).ok().and_then(|value| {
            value
                .split(',')
                .map(str::trim)
                .find(|s| !s.is_empty())
                .map(str::to_string)
        })
    })
}

/// The address of the ID server: the host of the relay server, with the port of hbbs (`-p`) when it is not the
/// one the clients use by default.
fn id_server_address(relay: &str, port: &str) -> String {
    const DEFAULT_PORT: u16 = 21116;
    let host = host_without_port(relay);
    match port.trim().parse::<u16>() {
        Ok(port) if port != DEFAULT_PORT => {
            // an IPv6 address needs brackets in front of a port
            if host.contains(':') && !host.starts_with('[') {
                format!("[{host}]:{port}")
            } else {
                format!("{host}:{port}")
            }
        }
        _ => host,
    }
}

/// `host:port` without its port; an IPv6 address in brackets keeps its brackets.
fn host_without_port(server: &str) -> String {
    if let Some(end) = server.find(']') {
        return server[..=end].to_string();
    }
    match server.rsplit_once(':') {
        Some((host, port)) if !host.contains(':') && port.chars().all(|c| c.is_ascii_digit()) => {
            host.to_string()
        }
        _ => server.to_string(),
    }
}

/// The public key the clients must use: the one of `-k`, or else `id_ed25519.pub` in the working directory of
/// hbbs (`-k _` and no `-k` both use the key pair of the working directory).
fn server_public_key() -> Option<String> {
    let given = env::var("KEY").unwrap_or_default();
    match given.trim() {
        "" | "_" | "-" => public_half(&std::fs::read_to_string("id_ed25519.pub").ok()?),
        given => public_half(given),
    }
}

/// The public key of an Ed25519 key in base64. hbbs also accepts a **private** key with `-k` (see
/// `get_server_sk`): its second half is the public key, and the rest must never leave the server. Anything that
/// is not a key gives `None` rather than being returned as it is.
fn public_half(key: &str) -> Option<String> {
    const PUBLIC_KEY_BYTES: usize = 32;
    const SECRET_KEY_BYTES: usize = 64;
    let bytes = BASE64_STANDARD.decode(key.trim()).ok()?;
    match bytes.len() {
        PUBLIC_KEY_BYTES => Some(BASE64_STANDARD.encode(bytes)),
        SECRET_KEY_BYTES => Some(BASE64_STANDARD.encode(&bytes[SECRET_KEY_BYTES / 2..])),
        _ => None,
    }
}

/// Encodes the server settings the way the RustDesk clients import them: the JSON of the four values in
/// URL-safe base64 without padding, reversed (see `get_custom_server_from_config_string` in the client).
fn client_config_string(host: &str, relay: &str, api: &str, key: &str) -> String {
    #[derive(serde::Serialize)]
    struct CustomServer<'a> {
        host: &'a str,
        relay: &'a str,
        api: &'a str,
        key: &'a str,
    }
    let json = serde_json::to_string(&CustomServer {
        host,
        relay,
        api,
        key,
    })
    .unwrap_or_default();
    base64::prelude::BASE64_URL_SAFE_NO_PAD
        .encode(json)
        .chars()
        .rev()
        .collect()
}

/// The version of the latest official RustDesk client release, read from the redirect of its GitHub page
/// (`.../releases/latest` → `.../releases/tag/<version>`). The answer is kept for six hours, a failure for
/// ten minutes, so the console does not call GitHub each time the dialog opens.
async fn latest_official_client_version() -> Option<String> {
    use std::time::{Duration, Instant};
    static CACHE: tokio::sync::Mutex<Option<(Instant, Option<String>)>> =
        tokio::sync::Mutex::const_new(None);
    let mut cache = CACHE.lock().await;
    if let Some((at, version)) = cache.as_ref() {
        let ttl = if version.is_some() { 6 * 3600 } else { 600 };
        if at.elapsed() < Duration::from_secs(ttl) {
            return version.clone();
        }
    }
    let version = async {
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(5))
            .build()
            .ok()?;
        let response = client
            .head("https://github.com/rustdesk/rustdesk/releases/latest")
            .send()
            .await
            .ok()?;
        let location = response
            .headers()
            .get(reqwest::header::LOCATION)?
            .to_str()
            .ok()?;
        version_from_release_url(location)
    }
    .await;
    *cache = Some((Instant::now(), version.clone()));
    version
}

/// `https://github.com/<owner>/<repo>/releases/tag/1.5.5` → `1.5.5`. Only digits, letters, `.` and `-` are
/// accepted, since the version ends up in download links.
fn version_from_release_url(url: &str) -> Option<String> {
    let (_, tag) = url.trim_end_matches('/').rsplit_once("/releases/tag/")?;
    (!tag.is_empty()
        && tag
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-'))
    .then(|| tag.to_string())
}

/// # Set the note of a connection
///
/// Allowed to the user of the connection and to the administrators.
#[openapi(tag = "audit")]
#[put("/api/audit", format = "application/json", data = "<request>")]
async fn audit_note(
    state: &State<ApiState>,
    user: AuthenticatedUser,
    request: Json<AuditNoteRequest>,
) -> Result<(), status::Custom<()>> {
    let is_admin = state
        .is_current_user_admin(&user.info)
        .await
        .unwrap_or(false);
    if state
        .audit_conn_set_note(&request.guid, &request.note, &user.info.user_id, is_admin)
        .await
    {
        Ok(())
    } else {
        Err(status::Custom(rocket::http::Status::Forbidden, ()))
    }
}

/// # The history of the connections
///
/// Newest first. The administrators get all the connections, the other users their own. `q` is searched in the
/// device (id and name), the controlling device, the account, the address and the note; `from` and `to` are days
/// (`YYYY-MM-DD`).
#[openapi(tag = "audit")]
#[get("/api/audit/conn?<current>&<pageSize>&<q>&<from>&<to>")]
async fn audit_conn_list(
    state: &State<ApiState>,
    user: AuthenticatedUser,
    current: Option<u32>,
    #[allow(non_snake_case)] pageSize: Option<u32>,
    q: Option<&str>,
    from: Option<&str>,
    to: Option<&str>,
) -> Json<AuditConnList> {
    let is_admin = state
        .is_current_user_admin(&user.info)
        .await
        .unwrap_or(false);
    let page_size = pageSize.unwrap_or(50).clamp(1, 1000);
    let offset = (current.unwrap_or(1).max(1) - 1).saturating_mul(page_size);
    let only = if is_admin {
        None
    } else {
        Some(&user.info.user_id)
    };
    let (total, data) = state
        .audit_conn_list(only, q, from, to, offset, page_size)
        .await;
    Json(AuditConnList { total, data })
}

#[openapi(tag = "login")]
#[post("/api/logout", format = "application/json", data = "<request>")]
async fn logout(
    state: &State<ApiState>,
    user: AuthenticatedUser,
    request: Json<CurrentUserRequest>,
) -> Result<Json<LogoutReply>, status::Unauthorized<()>> {
    log::debug!("logout on the device {:?}", request.id);

    let _ = unwrap_or_return!(state
        .user_logout(&user.info)
        .await
        .ok_or(Err(status::Unauthorized::<()>(()))));

    let reply = LogoutReply {
        data: String::new(),
    };

    state.check_maintenance().await;

    Ok(Json(reply))
}

/// # Heartbeat
///
/// This function is an API endpoint that is frequently hit by the client at the /api/heartbeat endpoint.
/// It updates the `last_online` field of the peer.
/// It is tagged with "peer" for OpenAPI documentation.
///
/// ## Parameters
///
/// - `request`: The request data, which includes the heartbeat information.  
///
/// ## Returns
///
/// This function always returns a `String` with the message "OK".  <br>
///
/// ## Errors
///
/// This function will return an error if the system is in maintenance mode.
#[openapi(tag = "peer")]
#[post("/api/heartbeat", format = "application/json", data = "<request>")]
async fn heartbeat(state: &State<ApiState>, request: Json<HeartbeatRequest>) -> String {
    // without the uuid, which the server accepts as proof of being the device
    log::debug!("heartbeat: {:?} version {}", request.id, request.ver);
    let heartbeat = request.0;
    let res = state.update_heartbeat(heartbeat).await;
    log::debug!("res: {:?}", res);
    "OK".to_string()
}

/// # Set the System Info
///
/// This function is an API endpoint that allows a connected client to update its system information.
/// It is tagged with "peer" for OpenAPI documentation.
///
/// ## Parameters
///
/// - `request`: The request data, which includes the system information.  
///
/// ## Returns
///
/// If successful, this function returns a `String` with the message "SYSINFO_UPDATED".  <br>
/// If the system info is not found, this function returns a `String` with the message "ID_NOT_FOUND".  <br>
///
/// ## Errors
///
/// This function will return an error if the system is in maintenance mode, or if the system info is not found.
///
#[openapi(tag = "peer")]
#[post("/api/sysinfo", format = "application/json", data = "<request>")]
async fn sysinfo(state: &State<ApiState>, request: Json<utils::SystemInfo>) -> String {
    let sysinfo = request.0;
    let res = state.update_systeminfo(sysinfo).await;

    if res.is_none() {
        return "ID_NOT_FOUND".to_string();
    } else {
        return "SYSINFO_UPDATED".to_string();
    }
}

/// # Get the List of Users
///
/// This function is an API endpoint that allows an authenticated admin to retrieve a paginated list of users.
/// It is tagged with "user" for OpenAPI documentation.
///
/// ## Parameters
///
/// - `current`: The current page number.  
///
/// - `pageSize`: The number of users per page.  
///
/// - `email`: The email to filter the users by.  
///
/// - `name`: The name to filter the users by.  
///
/// ## Returns
///
/// If successful, this function returns a `Json<UserList>` object, which includes a success message, the total number of users, and the list of users.  <br>
/// If no users are found, this function returns a `status::NotFound` error.  <br>
///
/// ## Errors
///
/// This function will return an error if the system is in maintenance mode, or if no users are found.
///
/// # Example
///
/// GET /api/user-list?current=1&pageSize=10&email=test@test.com&name=Test
#[openapi(tag = "user")]
#[get(
    "/api/user-list?<current>&<pageSize>&<email>&<name>",
    format = "application/json"
)]
async fn users(
    state: &State<ApiState>,
    _user: AuthenticatedAdmin,
    current: u32,
    #[allow(non_snake_case)] pageSize: u32,
    email: Option<&str>,
    name: Option<&str>,
) -> Result<Json<UserList>, status::NotFound<()>> {
    log::debug!("users");
    state.check_maintenance().await;

    let email = if email.is_some() && email.unwrap().is_empty() {
        None
    } else {
        email
    };
    let res = state.get_all_users(name, email, current, pageSize).await;
    if res.is_none() {
        return Err(status::NotFound::<()>(()));
    }
    let response = UserList {
        msg: "success".to_string(),
        total: res.len() as u32,
        data: res.unwrap(),
    };

    Ok(Json(response))
}

/// # Get the List of Groups
///
/// This function is an API endpoint that allows an authenticated admin to retrieve a paginated list of groups.
/// It is tagged with "group" for OpenAPI documentation.
///
/// ## Parameters
///
/// - `current`: The current page number.  
///
/// - `pageSize`: The number of groups per page.  
///
/// ## Returns
///
/// If successful, this function returns a `Json<GroupsResponse>` object, which includes a success message, the total number of groups, and the list of groups.  <br>
/// If no groups are found, this function returns a `status::NotFound` error.  <br>
///
/// ## Errors
///
/// This function will return an error if the system is in maintenance mode, or if no groups are found.
///
/// # Example
///
/// GET /api/groups?current=1&pageSize=10
#[openapi(tag = "group")]
#[get("/api/groups?<current>&<pageSize>", format = "application/json")]
async fn groups(
    state: &State<ApiState>,
    _user: AuthenticatedAdmin,
    #[allow(unused_variables)] current: u32,
    #[allow(non_snake_case, unused_variables)] pageSize: u32,
) -> Result<Json<GroupsResponse>, status::NotFound<()>> {
    log::debug!("groups");
    state.check_maintenance().await;
    let offset = if current < 1 { 0 } else { current - 1 };
    let page_size = if pageSize < 1 {
        u32::max_value()
    } else {
        pageSize
    };
    let groups = state.get_groups(offset, page_size).await;
    if groups.is_none() {
        return Err(status::NotFound::<()>(()));
    }
    let groups = groups.unwrap();
    let response = GroupsResponse {
        msg: "success".to_string(),
        total: groups.len() as u32,
        data: groups,
    };

    Ok(Json(response))
}

/// # Get a Group
///
/// This function is an API endpoint that allows an authenticated admin to retrieve a group.
/// It is tagged with "group" for OpenAPI documentation.
///
/// ## Parameters
///
/// - `guid`: The GUID of the group to retrieve.
///
/// ## Returns
///
/// If successful, this function returns a `Json<Group>` object
/// If the group is not found, this function returns a `status::NotFound` error.
#[openapi(tag = "group")]
#[get("/api/group/<guid>", format = "application/json")]
async fn group_get(
    state: &State<ApiState>,
    _user: AuthenticatedAdmin,
    guid: String,
) -> Result<Json<utils::Group>, status::NotFound<()>> {
    log::debug!("group_get");
    state.check_maintenance().await;
    let group = state.get_group(guid.as_str()).await;
    if group.is_none() {
        return Err(status::NotFound::<()>(()));
    }
    Ok(Json(group.unwrap()))
}

/// # Add a Group
///
/// This function is an API endpoint that allows an authenticated admin to add a new group.
/// It is tagged with "group" for OpenAPI documentation..<br>
/// Todo allow to use different team
///
/// ## Parameters
///
/// - `request`: The request data, which includes the details of the group to be added.  <br>
///
/// ## Returns
///
/// If successful, this function returns a `Json<UsersResponse>` object, which includes a success message, the total number of groups, and the list of groups.  <br>
/// If the admin is not authorized, this function returns a `status::Unauthorized` error.  <br>
///
/// ## Errors
///
/// This function will return an error if the system is in maintenance mode, or if the admin is not authorized.
///
/// # Example
///
/// POST /api/group
/// {"name":"new group","password":"string","confirm-password":"string","email":"string","is_admin":false,"group_name":"string"}
#[openapi(tag = "group")]
#[post("/api/group", format = "application/json", data = "<request>")]
async fn group_add(
    state: &State<ApiState>,
    _user: AuthenticatedAdmin,
    request: Json<AddGoupRequest>,
) -> Result<Json<UsersResponse>, status::Unauthorized<()>> {
    log::debug!("create_group");
    state.check_maintenance().await;

    let request = request.into_inner();
    let _res = state
        .create_group(request.name.as_str(), "Default", request.note.as_str()) // Todo allow to use different team
        .await;
    let _ = state
        .set_group_access(
            request.name.as_str(),
            &request.allowed_outgoings,
            &request.allowed_incomings,
        )
        .await;
    let response = UsersResponse {
        msg: "success".to_string(),
        total: 1,
        data: "[{}]".to_string(),
    };

    Ok(Json(response))
}

/// # Update a group
///
/// This function is an API endpoint that allows an authenticated admin to update a group.<br>
/// Todo allow to use different team
///
/// ## Parameters
///
/// - `guid`: The request data, which includes the details of the group to be updated.  <br>
///
/// ## Returns
///
/// If successful, this function returns a `Json<UsersResponse>` object, which includes a success message, the total number of groups, and the list of groups.  <br>
#[openapi(tag = "group")]
#[put("/api/group", format = "application/json", data = "<request>")]
async fn group_update(
    state: &State<ApiState>,
    _user: AuthenticatedAdmin,
    request: Json<UpdateGoupRequest>,
) -> Result<Json<UsersResponse>, status::Unauthorized<()>> {
    log::debug!("update_group");
    state.check_maintenance().await;

    let request = request.into_inner();
    let _res = state
        .update_group(
            request.guid.as_str(),
            request.name.as_str(),
            "Default", // Todo allow to use different team
            request.note.as_str(),
        )
        .await;
    let _ = state
        .set_group_access(
            request.guid.as_str(),
            &request.allowed_outgoings,
            &request.allowed_incomings,
        )
        .await;
    let response = UsersResponse {
        msg: "success".to_string(),
        total: 1,
        data: "[{}]".to_string(),
    };

    Ok(Json(response))
}

/// # Delete a group
///
/// This function is an API endpoint that allows an authenticated admin to delete a group.
/// It is tagged with "group" for OpenAPI documentation.
///
/// ## Parameters
///
/// - `guid`: The GUID of the group to delete. The request has no body.
///
/// ## Returns
///
/// An empty answer with status 200 when the group is deleted.
///
/// ## Errors
///
/// - 404 when no group has this GUID.
/// - 409 when users still belong to the group: move them to another group first.
#[openapi(tag = "group")]
#[delete("/api/group/<guid>")]
async fn group_delete(
    state: &State<ApiState>,
    _user: AuthenticatedAdmin,
    guid: &str,
) -> Result<(), status::Custom<()>> {
    log::debug!("group_delete");
    state.check_maintenance().await;
    match state.delete_group(guid).await {
        Ok(()) => Ok(()),
        Err(state::DeleteGroupError::NotFound) => Err(status::Custom(Status::NotFound, ())),
        Err(state::DeleteGroupError::NotEmpty) => Err(status::Custom(Status::Conflict, ())),
        Err(state::DeleteGroupError::Internal) => {
            Err(status::Custom(Status::InternalServerError, ()))
        }
    }
}

/// # Get Peers
///
/// This function is an API endpoint that retrieves the list of all peers in the network.
/// It is tagged with "peer" for OpenAPI documentation.
///
/// ## Parameters
///
/// - none
///
/// ## Returns
///
/// If successful, this function returns a `Json<PeersResponse>` object, which includes a success message, the total number of peers, and the list of peers.  <br>
/// If no peers are found, this function returns a `status::NotFound` error.  <br>
///
/// ## Errors
///
/// This function will return an error if the system is in maintenance mode, or if no peers are found.
///
/// # Example
///
/// GET /api/peers
#[openapi(tag = "peer")]
#[get("/api/peers", format = "application/json")]
async fn peers(
    state: &State<ApiState>,
    user: AuthenticatedUser,
) -> Result<Json<PeersResponse>, status::NotFound<()>> {
    log::debug!("peers");
    state.check_maintenance().await;
    let peers = state.get_visible_peers(&user.info).await;

    if peers.is_none() {
        return Err(status::NotFound::<()>(()));
    }
    Ok(Json(PeersResponse {
        msg: "success".to_string(),
        total: peers.len() as u32,
        data: peers.unwrap(),
    }))
}

/// # Count Peers per platform
///
/// This function is an API endpoint that retrieves the count of peers per platform.
/// It is tagged with "peer" for OpenAPI documentation.
///
/// ## Parameters
///
/// - `platform`: The platform to filter the peers by (windows, macos, linux, android or all). <br>
///
/// ## Returns
///
/// If successful, this function returns a `Json<PeersCountResponse>` object, which includes the total number of peers for the specified platform.  <br>
///
#[openapi(tag = "peer")]
#[get("/api/peers/count/<platform>", format = "application/json")]
async fn peers_count(
    state: &State<ApiState>,
    _user: AuthenticatedAdmin,
    platform: String,
) -> Result<Json<PeersCountResponse>, status::NotFound<()>> {
    let count = match platform.to_lowercase().as_str() {
        "windows" => {
            let count = state.get_peers_count(Platform::Windows).await;
            log::debug!("peers_count: {:?}", count);
            count
        }
        "mac" | "macos" => {
            let count = state.get_peers_count(Platform::MacOS).await;
            log::debug!("peers_count: {:?}", count);
            count
        }
        "linux" => {
            let count = state.get_peers_count(Platform::Linux).await;
            log::debug!("peers_count: {:?}", count);
            count
        }
        "android" => {
            let count = state.get_peers_count(Platform::Android).await;
            log::debug!("peers_count: {:?}", count);
            count
        }
        "all" => {
            let count = state.get_peers_count(Platform::All).await;
            log::debug!("peers_count: {:?}", count);
            count
        }
        _ => 0,
    };
    return Ok(Json(PeersCountResponse { total: count }));
}

/// # Get the List of cpus used by the peers
///
/// This function is an API endpoint that retrieves the count of cpus used by the peers.
/// It is tagged with "peer" for OpenAPI documentation.
///
/// ## Parameters
///
/// ## Returns
///
/// If successful, this function returns a `Json<Vec<CpuCount>>` object, which includes the total number of cpus used by the peers.  <br>
#[openapi(tag = "peer")]
#[get("/api/peers/cpus", format = "application/json")]
async fn peers_cpus(
    state: &State<ApiState>,
    _user: AuthenticatedAdmin,
) -> Result<Json<Vec<CpuCount>>, status::NotFound<()>> {
    let cpus = state.get_cpus_count().await;
    return Ok(Json(cpus));
}

/// # Login Options
///
/// This is called by the client for knowing the Oauth2 provider(s) available
/// You must provide a list of Oauth2 providers in the `oauth2.toml` config file
/// The config file can be overridden by the `OAUTH2_CONFIG_FILE` environment variable
///
/// This function is an API endpoint that is called by the client to get the list of available OAuth2 providers.
/// The list of providers is defined in the `oauth2.toml` config file, which can be overridden by the `OAUTH2_CONFIG_FILE` environment variable.
/// It is tagged with "login" for OpenAPI documentation.
///
/// ## Limitations
///
/// It needs to be completed for mapping the username and email from the OAuth2 provider to the SCTGDesk user.
///
/// ## Parameters
///
/// - none
///
/// ## Returns
///
/// If successful, this function returns a `Json<Vec<String>>` object, which includes the list of available OAuth2 providers.  <br>
/// If the config file is not found or cannot be read, this function returns a `status::Unauthorized` error.  <br>
///
/// ## Errors
///
/// This function will return an error if the system is in maintenance mode, or if the config file is not found or cannot be read.
///
/// # Example
///
/// GET /api/login-options
#[openapi(tag = "login")]
#[get("/api/login-options", format = "application/json")]
async fn login_options(
    state: &State<ApiState>,
) -> Result<Json<Vec<String>>, status::Unauthorized<()>> {
    // No configured provider is a valid setup (password login only): answer with an empty list
    // instead of an error, otherwise the client cannot display the login page.
    let providers: Vec<String> = state
        .get_oauth2_config(oauth2::get_providers_config_file().as_str())
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|p| p.op_auth_string)
        .collect();
    Ok(Json(providers))
}

/// OIDC Auth request
///
/// This entrypoint is called by the client for getting the authorization url for the Oauth2 provider he chooses
///
/// For testing you can generate a valid uuid field with the following command: `uuidgen | base64`
/// # OIDC Auth Request
///
/// This function is an API endpoint that is called by the client to get the authorization URL for the chosen OAuth2 provider.
/// It is tagged with "login" for OpenAPI documentation.
///
/// ## Parameters
///
/// - `request`: The request data, which includes the chosen OAuth2 provider and a UUID.  <br> For testing you can generate a valid uuid field with the following command: `uuidgen | base64`
///
/// ## Returns
///
/// If successful, this function returns a `Json<OidcAuthUrl>` object, which includes the authorization URL and a session code.  <br>
/// If the UUID is invalid or the OAuth2 provider is not found, this function returns an `OidcAuthUrl` object with an empty URL and an error code.  <br>
///
/// ## Errors
///
/// This function will return an error if the system is in maintenance mode, or if the UUID is invalid or the OAuth2 provider is not found.
///
/// # Example
///
/// POST /api/oidc/auth
/// {
///     "op": "github",
///     "uuid": "generated_uuid_base64_encoded"
/// }
#[openapi(tag = "login")]
#[post("/api/oidc/auth", format = "application/json", data = "<request>")]
async fn oidc_auth(
    state: &State<ApiState>,
    request: ExtendedJson<OidcAuthRequest>,
) -> Json<OidcAuthUrl> {
    let headers = request.headers();
    let request = request.data;

    let uuid_code = Uuid::new_v4().to_string();
    let uuid_decoded = BASE64_STANDARD.decode(request.uuid.clone());
    if uuid_decoded.is_err() {
        return Json(OidcAuthUrl {
            url: "".to_string(),
            code: "UUID_ERROR".to_string(),
        });
    }
    let uuid_decoded = uuid_decoded.unwrap();
    let uuid_client = String::from_utf8(uuid_decoded).unwrap();
    let callback_url = format!("{}/api/oidc/callback", get_host(headers.clone()));
    let providers_config = state
        .get_oauth2_config(oauth2::get_providers_config_file().as_str())
        .await;
    if providers_config.is_none() {
        return Json(OidcAuthUrl {
            url: "".to_string(),
            code: "".to_string(),
        });
    }
    let providers_config = providers_config.unwrap();
    let provider_config = providers_config
        .iter()
        .find(|config| config.op == request.op);

    if provider_config.is_none() {
        return Json(OidcAuthUrl {
            url: "".to_string(),
            code: "".to_string(),
        });
    }
    let provider_config = provider_config.unwrap();
    let provider_trait_object: Arc<dyn OAuthProvider> = {
        match provider_config.provider {
            oauth2::Provider::Github => Arc::new(oauth2::github_provider::GithubProvider::new()),
            oauth2::Provider::Gitlab => todo!(),
            oauth2::Provider::Google => todo!(),
            oauth2::Provider::Apple => todo!(),
            oauth2::Provider::Okta => todo!(),
            oauth2::Provider::Facebook => todo!(),
            oauth2::Provider::Azure => todo!(),
            oauth2::Provider::Auth0 => todo!(),
            oauth2::Provider::Dex => Arc::new(oauth2::dex_provider::DexProvider::new()),
            oauth2::Provider::Oauth2 => Arc::new(oauth2::oauth2_provider::Oauth2Provider::new()),
        }
    };

    let redirect_url =
        provider_trait_object.get_redirect_url(callback_url.as_str(), uuid_code.as_str());
    let _oidc_session = state
        .insert_oidc_session(
            uuid_code.clone(),
            OidcState {
                id: request.id.clone(),
                uuid: uuid_client,
                code: None,
                auth_token: None,
                redirect_url: Some(redirect_url.clone()),
                callback_url: Some(callback_url),
                provider: Some(provider_trait_object),
                name: None,
                verified_emails: Vec::new(),
                console: request.console,
            },
        )
        .await;
    // not `uuid_code`: whoever has it receives the session at the end of the sign-in
    log::debug!("oidc_auth: sign-in started");

    Json(OidcAuthUrl {
        url: redirect_url.clone(),
        code: uuid_code,
    })
}

/// # OIDC Auth Callback
///
/// This function is an API endpoint that serves as the OAuth2 callback.
/// It exchanges the authorization code for an access token and stores it in the state.
/// It is tagged with "login" for OpenAPI documentation.
///
/// ## Parameters
///
/// - `code`: The authorization code received from the OIDC provider.  
///
/// - `state`: The state parameter received from the OIDC provider. This is the session code.  
///
/// ## Returns
///
/// If successful, this function returns "OK" (or, for a sign-in started by the web console in redirect mode, redirects to `/ui/login?oidc_code=<session code>`).  <br>
/// If the session does not exist or the code exchange fails, this function returns "ERROR".  <br>
///
/// ## Errors
///
/// This function will return an error if the system is in maintenance mode, or if the session does not exist or the code exchange fails.
///
/// # Example
///
/// GET /api/oidc/callback?code=authorization_code&state=session_code
#[openapi(tag = "login")]
#[get("/api/oidc/callback?<code>&<state>")]
async fn oidc_callback(
    apistate: &State<ApiState>,
    code: &str,
    state: &str,
) -> Result<Redirect, String> {
    let oidc_code = state; // this is the session code
    let oidc_authorization_code = code;
    let updated_oidc_session = apistate
        .oidc_session_exchange_code(oidc_authorization_code.to_string(), oidc_code.to_string())
        .await;
    if updated_oidc_session.is_none() {
        return Err("ERROR".to_string());
    }
    // The console signs in by redirecting its own tab when the browser blocked the popup: it must get the
    // browser back. `state` is a UUID generated by us, but it comes from the URL, so only the lookup result
    // (a flag) decides, and the target is a fixed path plus the code as a query value.
    if apistate.oidc_session_is_console(oidc_code).await {
        let target = format!("/ui/login?oidc_code={}", urlencoding_code(oidc_code));
        return Ok(Redirect::to(target));
    }
    // `Err` is only how this Result carries the plain-text answer of the RustDesk clients (HTTP 200 either way)
    Err("OK".to_string())
}

/// Keeps only the characters of a UUID, so the session code can be put in a URL without any escaping.
fn urlencoding_code(code: &str) -> String {
    code.chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .collect()
}

/// # OIDC State
///
/// This function is an API endpoint that checks the state of an OpenID Connect (OIDC) session.
/// It is tagged with "login" for OpenAPI documentation.
///
/// ## Parameters
///
/// - `code`: The authorization code received from the OIDC provider.  
///
/// - `id`: The identifier of the OIDC session.  
///
/// - `uuid`: The UUID of the OIDC session.  
///
/// ## Returns
///
/// If successful, this function returns a `Json<Option<OidcResponse>>` object.  <br>
/// If the session does not exist, this function returns `Json(None)`.  <br>
///
/// ## Errors
///
/// This function will return an error if the system is in maintenance mode, or if the session does not exist.
///
/// # Example
///
/// GET /api/oidc/auth-query?code=authorization_code&id=session_id&uuid=session_uuid
#[openapi(tag = "login")]
#[get("/api/oidc/auth-query?<code>&<id>&<uuid>")]
async fn oidc_state(
    state: &State<ApiState>,
    code: &str,
    id: &str,
    uuid: &str,
) -> Json<Option<OidcResponse>> {
    log::debug!("oidc_state of the device {:?}", id);

    let res = state.oidc_check_session(code.to_string()).await;

    if res.is_none() {
        return Json(None);
    }

    let (token, username, userinfo) = res.unwrap();
    state.record_device_login(&username, id).await;
    let auth_response = OidcResponse {
        access_token: token.to_base64(),
        type_field: "access_token".to_string(),
        tfa_type: "".to_string(),
        secret: "".to_string(),
        user: OidcUser {
            name: username,
            email: "".to_string(),
            note: "".to_string(),
            status: OidcUserStatus::Normal.into(),
            info: OidcUserInfo {
                email_verification: false,
                email_alarm_notification: false,
                login_device_whitelist: Vec::<String>::new(),
                other: HashMap::<String, String>::new(),
            },
            is_admin: userinfo.admin,
            third_auth_type: "Oauth2".to_string(),
        },
    };

    Json(Some(auth_response))
}

/// # Get Personal Address Book
///
/// This function is an API endpoint that retrieves the personal address book of the authenticated user.
/// It is tagged with "address book" for OpenAPI documentation.
///
/// ## Parameters
///
/// - none
///
/// ## Returns
///
/// If successful, this function returns a `Json<AbPersonal>` object.  <br>
/// If the user is not authorized to access their personal address book, this function returns a `status::Unauthorized` error.  <br>
///
/// ## Errors
///
/// This function will return an error if the system is in maintenance mode, or if the user is not authorized to access their personal address book.
///
/// # Example
///
/// POST /api/ab/personal
#[openapi(tag = "address book")]
#[post("/api/ab/personal")]
async fn ab_personal(
    state: &State<ApiState>,
    user: AuthenticatedUser,
) -> Result<Json<AbPersonal>, status::Unauthorized<()>> {
    state.check_maintenance().await;
    let guid = state.get_ab_personal_guid(user.info.user_id.clone()).await;
    if guid.is_none() {
        return Err(status::Unauthorized::<()>(()));
    }
    let guid = guid.unwrap();
    log::debug!("user: {:?} ab_personal: {:?}", user.info.user_id, guid);
    let ab_personal = AbPersonal {
        guid: guid,
        error: None,
    };
    Ok(Json(ab_personal))
}

/// # Get the Tags
///
/// This function is an API endpoint that retrieves all tags from an address book.
/// It is tagged with "address book" for OpenAPI documentation.
///
/// ## Parameters
///
/// - `ab`: The identifier of the address book.  
///
/// ## Returns
///
/// If successful, this function returns a JSON array of `AbTag` objects.  <br>
/// If the address book does not exist or the user is not authorized to access it, this function returns a `status::NotFound` error.  <br>
///
/// ## Errors
///
/// This function will return an error if the system is in maintenance mode, or if the address book does not exist or the user is not authorized to access it.
///
/// # Example
///
/// POST /api/ab/tags/018fab24-0ae5-731c-be23-88aa4518ea26
#[openapi(tag = "address book")]
#[post("/api/ab/tags/<ab>")]
async fn ab_tags(
    state: &State<ApiState>,
    user: AuthenticatedUser,
    ab: &str,
) -> Result<Json<Vec<AbTag>>, status::Custom<()>> {
    if state.ab_access(&user.info, ab).await < 1 {
        return Err(forbidden());
    }
    state.check_maintenance().await;
    let ab_tags = state.get_ab_tags(ab).await;
    if ab_tags.is_none() {
        return Err(status::Custom(Status::NotFound, ()));
    }
    let ab_tags = ab_tags.unwrap();
    Ok(Json(ab_tags))
}

/// # Add a Tag
///
/// This function is an API endpoint that adds a new tag to an address book.
/// It is tagged with "address book" for OpenAPI documentation.
///
/// ## Parameters
///
/// - `ab`: The identifier of the address book.  
///
/// - `request`: A JSON object containing the new tag to be added.  
///
/// ## Returns
///
/// If successful, this function returns an `ActionResponse::Empty` object.  <br>
/// If the tag already exists or the user is not authorized to add it, this function returns a `status::Unauthorized` error.  <br>
///
/// ## Errors
///
/// This function will return an error if the system is in maintenance mode, or if the tag already exists or the user is not authorized to add it.
///
/// # Example
///
/// POST /api/ab/tag/add/018fab24-0ae5-731c-be23-88aa4518ea26
/// Content-Type: application/json
///
/// {"name": "tag1", "color": "#FF0000"}
#[openapi(tag = "address book")]
#[post(
    "/api/ab/tag/add/<ab>",
    format = "application/json",
    data = "<request>"
)]
async fn ab_tag_add(
    state: &State<ApiState>,
    user: AuthenticatedUser,
    ab: &str,
    request: Json<AbTag>,
) -> Result<ActionResponse, status::Custom<()>> {
    if state.ab_access(&user.info, ab).await < 2 {
        return Err(forbidden());
    }
    state.check_maintenance().await;
    let ab_tag = request.0;
    log::debug!("ab_tag_add: {:?}", ab_tag);
    state.add_ab_tag(ab, ab_tag).await;
    Ok(ActionResponse::Empty)
}

/// # Update a Tag
///
/// This function is an API endpoint that updates a tag in an address book.
/// It is tagged with "address book" for OpenAPI documentation.
///
/// ## Parameters
///
/// - `ab`: The identifier of the address book.  
///
/// - `request`: A JSON object containing the updated tag.  
///
/// ## Returns
///
/// If successful, this function returns an `ActionResponse::Empty` object.  <br>
/// If the tag does not exist or the user is not authorized to update it, this function returns a `status::Unauthorized` error.  <br>
///
/// ## Errors
///
/// This function will return an error if the system is in maintenance mode, or if the tag does not exist or the user is not authorized to update it.
///
/// # Example
///
/// PUT /api/ab/tag/update/018fab24-0ae5-731c-be23-88aa4518ea26
/// Content-Type: application/json
///
/// {"name": "tag1", "color": "#FF0000"}
#[openapi(tag = "address book")]
#[put(
    "/api/ab/tag/update/<ab>",
    format = "application/json",
    data = "<request>"
)]
async fn ab_tag_update(
    state: &State<ApiState>,
    user: AuthenticatedUser,
    ab: &str,
    request: Json<AbTag>,
) -> Result<ActionResponse, status::Custom<()>> {
    if state.ab_access(&user.info, ab).await < 2 {
        return Err(forbidden());
    }
    state.check_maintenance().await;
    let ab_tag = request.0;
    log::debug!("ab_tag_update: {:?}", ab_tag);
    state.add_ab_tag(ab, ab_tag).await;
    Ok(ActionResponse::Empty)
}

/// # Rename a Tag
///
/// This function is an API endpoint that renames a tag in an address book.
/// It is tagged with "address book" for OpenAPI documentation.
///
/// ## Parameters
///
/// - `ab`: The identifier of the address book.
///
/// - `request`: A JSON object containing the old and new names of the tag.
///
/// ## Returns
///
/// If successful, this function returns an `ActionResponse::Empty` object.  <br>
/// If the tag does not exist or the user is not authorized to access it, this function returns a `status::Unauthorized` error.  <br>
///
/// ## Errors
///
/// This function will return an error if the system is in maintenance mode, or if the tag does not exist or the user is not authorized to access it.
///
/// # Example
///
/// PUT /api/ab/tag/rename/018fab24-0ae5-731c-be23-88aa4518ea26
/// Content-Type: application/json
///
/// {"old": "tag1", "new": "tag2"}
#[openapi(tag = "address book")]
#[put(
    "/api/ab/tag/rename/<ab>",
    format = "application/json",
    data = "<request>"
)]
async fn ab_tag_rename(
    state: &State<ApiState>,
    user: AuthenticatedUser,
    ab: &str,
    request: Json<AbTagRenameRequest>,
) -> Result<ActionResponse, status::Custom<()>> {
    if state.ab_access(&user.info, ab).await < 2 {
        return Err(forbidden());
    }
    state.check_maintenance().await;
    let ab_tag_old_name = request.0.old;
    let ab_tag_new_name = request.0.new;

    let ab_tag_old = state.get_ab_tag(ab, ab_tag_old_name.as_str()).await;
    if ab_tag_old.is_none() {
        return Err(status::Custom(Status::Unauthorized, ()));
    }
    let mut ab_tag_new = ab_tag_old.unwrap();
    ab_tag_new.name = ab_tag_new_name;
    state
        .rename_ab_tag(ab, ab_tag_old_name.as_str(), ab_tag_new)
        .await;
    Ok(ActionResponse::Empty)
}

/// # Delete a Tag
///
/// This function is an API endpoint that deletes a tag from an address book.
/// It is tagged with "address book" for OpenAPI documentation.
///
/// ## Parameters
///
/// - `ab`: The identifier of the address book.  
///
/// - `request`: A JSON object containing an array of tag names to be deleted.  
///
/// ## Returns
///
/// If successful, this function returns an `ActionResponse::Empty` object.  <br>
/// If the request is empty or the user is not authorized to access it, this function returns a `status::Unauthorized` error.  <br>
///
/// ## Errors
///
/// This function will return an error if the system is in maintenance mode, or if the request is empty or the user is not authorized to access it.
///
/// # Example
///
/// DELETE /api/ab/tag/018fab24-0ae5-731c-be23-88aa4518ea26
/// Content-Type: application/json
///
/// ["tag1", "tag2"]
#[openapi(tag = "address book")]
#[delete("/api/ab/tag/<ab>", format = "application/json", data = "<request>")]
async fn ab_tag_delete(
    state: &State<ApiState>,
    user: AuthenticatedUser,
    ab: &str,
    request: Json<Vec<String>>,
) -> Result<ActionResponse, status::Custom<()>> {
    if state.ab_access(&user.info, ab).await < 2 {
        return Err(forbidden());
    }
    if request.0.is_empty() {
        return Err(status::Custom(Status::Unauthorized, ()));
    }
    let tags_to_delete = request.0;
    state.check_maintenance().await;
    state.delete_ab_tags(ab, tags_to_delete).await;
    Ok(ActionResponse::Empty)
}

/// # Get Shared Profiles
///
/// This function is an API endpoint that retrieves the shared profiles from an address book.
/// It is tagged with "address book" for OpenAPI documentation.
///
/// ## Parameters
///
/// - none
///
/// ## Returns
///
/// If successful, this function returns a `Json<AbSharedProfilesResponse>` object containing the shared profiles in the address book.  <br>
/// rule: 1: read, 2: write, 3: full control  <br>
/// If the address book does not exist or the user is not authorized to access it, this function returns a `status::Unauthorized` error.  <br>
///
/// ## Errors
///
/// This function will return an error if the system is in maintenance mode, or if the address book does not exist or the user is not authorized to access it.
///
/// # Example
///
/// {"data":[{"guid":"018fab24-0ae5-731c-be23-88aa4518ea26","name":"shared profile","owner":"admin","rule":3}],"total":2}
#[openapi(tag = "address book")]
#[post("/api/ab/shared/profiles")]
async fn ab_shared(
    state: &State<ApiState>,
    user: AuthenticatedUser,
) -> Result<Json<AbSharedProfilesResponse>, status::Unauthorized<()>> {
    state.check_maintenance().await;
    let is_admin = state
        .is_current_user_admin(&user.info)
        .await
        .unwrap_or(false);
    let shared_address_books = state.get_shared_address_books(user.info.user_id).await;
    let mut ab_shared_profiles = AbSharedProfilesResponse::default();
    for ab in shared_address_books.expect("shared_address_books is None") {
        let address_book = AbProfile {
            guid: ab.ab,
            name: ab.name.unwrap_or("".to_string()),
            owner: guid_into_uuid(ab.owner.expect("Invalid owner")).expect("Invalid GUID"),
            rule: if is_admin { 3 } else { ab.rule.unwrap_or(0) },
            ..Default::default()
        };
        ab_shared_profiles.data.push(address_book);
    }
    ab_shared_profiles.total = ab_shared_profiles.data.len() as u32;
    Ok(Json(ab_shared_profiles))
}

/// # Settings
///
/// This function is an API endpoint that retrieves the settings for an address book.<br>
/// TODO: Implement the settings for an address book.
#[openapi(tag = "address book")]
#[post("/api/ab/settings")]
async fn ab_settings(
    state: &State<ApiState>,
    _user: AuthenticatedUser,
) -> Result<Json<AbSettingsResponse>, status::Unauthorized<()>> {
    state.check_maintenance().await;
    let ab_settings = AbSettingsResponse {
        error: None,
        max_peer_one_ab: std::u32::MAX,
    };
    Ok(Json(ab_settings))
}

/// # List peers
///
/// This function is an API endpoint that lists the peers in an address book.
/// It is tagged with "address book" for OpenAPI documentation.
///
/// ## Parameters
///
/// - `current`: The current page number for pagination. This parameter is currently unused.
///
/// - `pageSize`: The number of items per page for pagination. This parameter is currently unused.
///
/// - `ab`: The identifier of the address book.
///
/// ## Returns
///
/// If successful, this function returns a `Json<AbPeersResponse>` object containing the peers in the address book.  <br>
/// If the address book does not exist or the user is not authorized to access it, this function returns a `status::Unauthorized` error.  <br>
///
/// ## Errors
///
/// This function will return an error if the system is in maintenance mode, or if the address book does not exist or the user is not authorized to access it.
///
#[openapi(tag = "address book")]
#[post("/api/ab/peers?<current>&<pageSize>&<ab>")]
async fn ab_peers(
    state: &State<ApiState>,
    user: AuthenticatedUser,
    #[allow(unused_variables)] current: u32,
    #[allow(non_snake_case, unused_variables)] pageSize: u32,
    ab: &str,
) -> Result<Json<AbPeersResponse>, status::Custom<()>> {
    if state.ab_access(&user.info, ab).await < 1 {
        return Err(forbidden());
    }
    state.check_maintenance().await;
    let ab_peers = state.get_ab_peers(ab).await;
    if ab_peers.is_none() {
        return Err(status::Custom(Status::Unauthorized, ()));
    }
    let ab_peers = ab_peers.unwrap();
    let ab_peer_response = AbPeersResponse {
        error: None,
        total: ab_peers.len() as u32,
        data: ab_peers,
    };
    Ok(Json(ab_peer_response))
}

/// # Add peer
///
/// This function is an API endpoint that adds a peer to an address book.
///
/// ## Parameters
///
/// - `ab`: The identifier of the address book.
///
/// - `request`: A JSON object containing the new peer information.
///
/// ## Returns
///
/// If successful, this function returns an `ActionResponse::Empty` object.
#[openapi(tag = "address book")]
#[post(
    "/api/ab/peer/add/<ab>",
    format = "application/json",
    data = "<request>"
)]
async fn ab_peer_add(
    state: &State<ApiState>,
    user: AuthenticatedUser,
    request: Json<AbPeer>,
    ab: &str,
) -> Result<ActionResponse, status::Custom<()>> {
    if state.ab_access(&user.info, ab).await < 2 {
        return Err(forbidden());
    }
    let ab_peer = request.0;
    state.check_maintenance().await;
    state.add_ab_peer(ab, ab_peer).await;
    Ok(ActionResponse::Empty)
}

/// # Update peer
///
/// This function is an API endpoint that updates a peer in an address book.
///
/// ## Parameters
///
/// - `ab`: The identifier of the address book.
///
/// - `request`: A JSON object containing the updated peer information.
///
/// ## Returns
///
/// If successful, this function returns an `ActionResponse::Empty` object.
#[openapi(tag = "address book")]
#[put(
    "/api/ab/peer/update/<ab>",
    format = "application/json",
    data = "<request>"
)]
async fn ab_peer_update(
    state: &State<ApiState>,
    user: AuthenticatedUser,
    request: Json<AbPeer>,
    ab: &str,
) -> Result<ActionResponse, status::Custom<()>> {
    if state.ab_access(&user.info, ab).await < 2 {
        return Err(forbidden());
    }
    let mut ab_peer = request.0;
    let old_ab_peer = state.get_ab_peer(ab, ab_peer.id.as_str()).await;
    if old_ab_peer.is_none() {
        return Err(status::Custom(Status::Unauthorized, ()));
    }
    let old_ab_peer = old_ab_peer.unwrap();
    ab_peer.hash = ab_peer.hash.or(old_ab_peer.hash);
    ab_peer.password = ab_peer.password.or(old_ab_peer.password);
    ab_peer.username = ab_peer.username.or(old_ab_peer.username);
    ab_peer.hostname = ab_peer.hostname.or(old_ab_peer.hostname);
    ab_peer.platform = ab_peer.platform.or(old_ab_peer.platform);
    ab_peer.alias = ab_peer.alias.or(old_ab_peer.alias);
    ab_peer.tags = ab_peer.tags.or(old_ab_peer.tags);
    ab_peer.force_always_relay = ab_peer
        .force_always_relay
        .or(old_ab_peer.force_always_relay);
    ab_peer.rdp_port = ab_peer.rdp_port.or(old_ab_peer.rdp_port);
    ab_peer.rdp_username = ab_peer.rdp_username.or(old_ab_peer.rdp_username);
    ab_peer.login_name = ab_peer.login_name.or(old_ab_peer.login_name);
    ab_peer.same_server = ab_peer.same_server.or(old_ab_peer.same_server);
    state.check_maintenance().await;
    state.add_ab_peer(ab, ab_peer).await;
    Ok(ActionResponse::Empty)
}

/// # Delete peer
///
/// This function is an API endpoint that deletes a peer from an address book.
///
/// ## Parameters
///
/// - `ab`: The identifier of the address book.
///
/// - `request`: A JSON object containing an array of peer IDs to be deleted.
///
/// ## Returns
///
/// If successful, this function returns an `ActionResponse::Empty` object.
#[openapi(tag = "address book")]
#[delete("/api/ab/peer/<ab>", format = "application/json", data = "<request>")]
async fn ab_peer_delete(
    state: &State<ApiState>,
    user: AuthenticatedUser,
    ab: &str,
    request: Json<Vec<String>>,
) -> Result<ActionResponse, status::Custom<()>> {
    if state.ab_access(&user.info, ab).await < 2 {
        return Err(forbidden());
    }
    if request.0.is_empty() {
        return Err(status::Custom(Status::Unauthorized, ()));
    }
    let peers_to_delete = request.0;
    state.check_maintenance().await;
    state.delete_ab_peer(ab, peers_to_delete).await;
    Ok(ActionResponse::Empty)
}

/// # List strategies
///
/// This function is an API endpoint that retrieves the list of all strategies. <br>
/// TODO: This function is currently unused.
///
#[openapi(tag = "todo")]
#[get("/api/stategies", format = "application/json")]
async fn strategies(
    state: &State<ApiState>,
    _user: AuthenticatedAdmin,
) -> Result<Json<UsersResponse>, status::NotFound<()>> {
    log::debug!("peers");
    state.check_maintenance().await;

    let response = UsersResponse {
        msg: "success".to_string(),
        total: 1,
        data: "[{}]".to_string(),
    };

    Ok(Json(response))
}

/// # Add user
///
/// This function is an API endpoint that adds a new user.
///
/// ## Parameters
///
/// - `request`: A JSON object containing the new user information.
///
/// ## Returns
///
/// If successful, this function returns a `Json<UsersResponse>` object containing the updated user information.
#[openapi(tag = "user")]
#[post("/api/user", format = "application/json", data = "<request>")]
async fn user_add(
    state: &State<ApiState>,
    _user: AuthenticatedAdmin,
    request: Json<AddUserRequest>,
) -> Result<Json<UsersResponse>, status::Unauthorized<()>> {
    log::debug!("create_user");
    state.check_maintenance().await;

    let user_parameters = request.0;
    if user_parameters.password != user_parameters.confirm_password {
        return Ok(Json(UsersResponse {
            msg: "error: Passwords mismatch".to_string(),
            total: 0,
            data: "[{}]".to_string(),
        }));
    }
    let res = state.add_user(user_parameters).await;
    if res.is_none() {
        return Err(status::Unauthorized::<()>(()));
    }
    let response = UsersResponse {
        msg: "success".to_string(),
        total: 1,
        data: "[{}]".to_string(),
    };

    Ok(Json(response))
}

/// The `msg` of an answer when a user could not be disabled or deleted (the console shows a failure when it is not
/// "success").
fn user_change_error(error: state::UserChangeError) -> &'static str {
    match error {
        state::UserChangeError::NotFound => "error: Unknown user",
        state::UserChangeError::LastAdmin => "error: The last active administrator must be kept",
        state::UserChangeError::Internal => "error: Internal error",
    }
}

/// # Delete user
///
/// This function is an API endpoint that deletes a user.
///
/// ## Parameters
///
/// - `request`: A JSON object containing the list of users to delete.
///
/// ## Returns
///
/// If successful, this function returns a `Json<UsersResponse>` object containing the number of users deleted.
#[openapi(tag = "user")]
#[delete("/api/user", format = "application/json", data = "<request>")]
async fn user_delete(
    state: &State<ApiState>,
    _user: AuthenticatedAdmin,
    request: Json<DeleteUserRequest>,
) -> Result<Json<UsersResponse>, status::Unauthorized<()>> {
    log::debug!("create_user");
    state.check_maintenance().await;

    let delete_users = request.0;

    let mut count = 0;
    let mut msg = "success";
    for uuid in delete_users.rows {
        match state.user_delete(uuid.as_str()).await {
            Ok(()) => count += 1,
            Err(e) => msg = user_change_error(e),
        }
    }
    let response = UsersResponse {
        msg: msg.to_string(),
        total: count,
        data: "[{}]".to_string(),
    };

    Ok(Json(response))
}

/// # Enable users
///
/// This function is an API endpoint that enables or disables users.
///
/// ## Parameters
///
/// - `request`: A JSON object containing the list of users to enable or disable.
///
/// ## Returns
///
/// If successful, this function returns a `Json<UsersResponse>` object containing the updated user information.
#[openapi(tag = "user")]
#[post("/api/enable-users", format = "application/json", data = "<request>")]
async fn user_enable(
    state: &State<ApiState>,
    _user: AuthenticatedAdmin,
    request: Json<EnableUserRequest>,
) -> Result<Json<UsersResponse>, status::Unauthorized<()>> {
    log::debug!("create_user");
    state.check_maintenance().await;

    let enable_users = request.0;

    let mut count = 0;
    let mut msg = "success";
    for uuid in enable_users.rows {
        match state
            .user_change_status(uuid.as_str(), enable_users.disable)
            .await
        {
            Ok(()) => count += 1,
            Err(e) => msg = user_change_error(e),
        }
    }
    let response = UsersResponse {
        msg: msg.to_string(),
        total: count,
        data: "[{}]".to_string(),
    };

    Ok(Json(response))
}

/// # Update user
///
/// This function is an API endpoint that updates a user.<br>
/// Normal user can only update themselves, admin can update any user.<br>
///
/// ## Parameters
///
/// - `request`: A JSON object containing the updated user information.
///
/// ## Returns
///
/// If successful, this function returns a `Json<UsersResponse>` object containing the updated user information.
#[openapi(tag = "user")]
#[put("/api/user", format = "application/json", data = "<request>")]
async fn user_update(
    state: &State<ApiState>,
    user: AuthenticatedUser,
    request: Json<UpdateUserRequest>,
) -> Result<Json<UsersResponse>, status::Custom<()>> {
    log::debug!("update_user");
    state.check_maintenance().await;
    let mut guid = uuid_into_guid(request.0.uuid.as_str());
    if guid.is_none() {
        guid = Some(user.info.user_id.clone());
    }

    let guid = guid.unwrap();
    let is_admin = state
        .is_current_user_admin(&user.info)
        .await
        .unwrap_or(false);

    if !is_admin && user.info.user_id != guid {
        return Err(status::Custom(Status::Unauthorized, ()));
    }
    let response = UsersResponse {
        msg: "success".to_string(),
        total: 1,
        data: "[{}]".to_string(),
    };
    let mut user_update = request.0;
    if !is_admin {
        // a user changes its own profile and password, not its rights or its status
        user_update.is_admin = None;
        user_update.status = None;
        // nor its group: it decides what the user may reach
        user_update.group_name = None;
    }
    // an update that could not be applied (e.g. an unknown group) is reported instead of answering "success"
    match state.user_update(guid, user_update).await {
        Ok(()) => Ok(Json(response)),
        Err(state::UserChangeError::NotFound) => Err(status::Custom(Status::NotFound, ())),
        Err(state::UserChangeError::LastAdmin) => Err(status::Custom(Status::Conflict, ())),
        Err(state::UserChangeError::Internal) => {
            Err(status::Custom(Status::InternalServerError, ()))
        }
    }
}

/// # Add OIDC Provider
///
/// This function is an API endpoint that adds an OIDC provider.
///
/// TODO: This function is currently unused.
#[openapi(tag = "todo")]
#[put("/api/oidc/settings", format = "application/json", data = "<_request>")]
async fn oidc_add(
    state: &State<ApiState>,
    _user: AuthenticatedAdmin,
    _request: Json<EnableUserRequest>,
) -> Result<Json<EnableUserRequest>, status::Unauthorized<()>> {
    log::debug!("Add OIDC Provider");
    state.check_maintenance().await;

    Err(status::Unauthorized::<()>(()))
}

/// # Get OIDC Providers
///
/// This function is an API endpoint that retrieves all OIDC providers.
///
/// TODO: This function is currently unused.
#[openapi(tag = "todo")]
#[get("/api/oidc/settings", format = "application/json")]
async fn oidc_get(
    state: &State<ApiState>,
    _user: AuthenticatedAdmin,
) -> Result<Json<OidcSettingsResponse>, status::Unauthorized<()>> {
    log::debug!("create_user");
    state.check_maintenance().await;
    Err(status::Unauthorized::<()>(()))
}

/// # Get Users for client
///
/// This function is an API endpoint that retrieves all users.
///
/// ## Parameters
///
/// - `current`: The current page number for pagination. This parameter is currently unused.
///
/// - `pageSize`: The number of items per page for pagination. This parameter is currently unused.
///
/// - `accessible`: A boolean value indicating whether the user is accessible. This parameter is currently unused.
///
/// - `status`: The status of the user. This parameter is currently unused.
///
/// ## Returns
///
/// If successful, this function returns a `Json<UserList>` object containing the users.
#[openapi(tag = "user")]
#[get(
    "/api/users?<current>&<pageSize>&<accessible>&<status>",
    format = "application/json"
)]
async fn users_client(
    state: &State<ApiState>,
    user: AuthenticatedUser,
    current: u32,
    #[allow(non_snake_case, unused_variables)] pageSize: u32,
    #[allow(unused_variables)] accessible: Option<bool>,
    #[allow(unused_variables)] status: Option<u32>,
) -> Result<Json<UserList>, status::NotFound<()>> {
    log::debug!("users");
    state.check_maintenance().await;

    // a user only sees the users of its own group and of the groups its group may connect to
    let res = match state.accessible_group_names(&user.info).await {
        None => state.get_all_users(None, None, current, pageSize).await,
        Some(names) => {
            let all = state.get_all_users(None, None, 1, u32::MAX / 2).await;
            let page_size = pageSize.max(1) as usize;
            let first = (current.max(1) as usize - 1).saturating_mul(page_size);
            all.map(|users| {
                users
                    .into_iter()
                    .filter(|u| names.contains(&u.group_name))
                    .skip(first)
                    .take(page_size)
                    .collect()
            })
        }
    };
    if res.is_none() {
        return Err(status::NotFound::<()>(()));
    }
    let response = UserList {
        msg: "success".to_string(),
        total: res.len() as u32,
        data: res.unwrap(),
    };

    Ok(Json(response))
}

/// # Device groups accessible to the user
///
/// The clients (1.4 and later) ask for it to fill the "accessible devices" tab; `total` and `data` are what they
/// read, in pages of `pageSize` starting at `current` = 1. The groups of this server are returned, by name.
#[openapi(tag = "group")]
#[get(
    "/api/device-group/accessible?<current>&<pageSize>",
    format = "application/json"
)]
async fn device_group_accessible(
    state: &State<ApiState>,
    user: AuthenticatedUser,
    current: Option<u32>,
    #[allow(non_snake_case)] pageSize: Option<u32>,
) -> Json<DeviceGroupsResponse> {
    state.check_maintenance().await;
    let mut groups = state.get_groups(0, 10_000).await.unwrap_or_default();
    // a user only sees its own group and the ones its group may connect to
    if let Some(names) = state.accessible_group_names(&user.info).await {
        groups.retain(|g| names.contains(&g.name));
    }
    let total = groups.len() as u32;
    let page_size = pageSize.unwrap_or(100).max(1) as usize;
    let first = (current.unwrap_or(1).max(1) as usize - 1).saturating_mul(page_size);
    let data = groups
        .into_iter()
        .skip(first)
        .take(page_size)
        .map(|g| DeviceGroupPayload { name: g.name })
        .collect();
    Json(DeviceGroupsResponse { total, data })
}

/// Get the software download url
///
/// # Arguments
///
/// * `key` - The key to the software download link: `w64` and `w32` (Windows 64 and 32 bits), `osx` (Mac with an
///   Intel processor), `osx-arm64` (Mac with Apple Silicon) or `ios`
///
/// # Usage
///
/// * it needs a valid S3 configuration file defined with the `S3CONFIG_FILE` environment variable
/// * a key of this file that contains `{version}` designates the newest version found in the bucket,
///   for example `master/sctgdesk-releases/sctgdesk-{version}-x86_64.exe`; a key without it is the
///   object itself. `ListBucket` is needed to list an Oracle Cloud bucket (see `docs/api.md`)
///
/// <pre>
/// [s3config]<br>
/// Page = "https://github.com/rustdesk/rustdesk/releases/latest"<br>
/// Endpoint = "https://s3.example.org"<br>
/// Region = "us-east-1"<br>
/// AccessKey = "your_access_key"<br>
/// SecretKey = "your_secret_key"<br>
/// Bucket = "your_bucket"<br>
/// Windows64Key = "master/sctgdesk-releases/sctgdesk-1.2.4-x86_64.exe"<br>
/// Windows32Key = "master/sctgdesk-releases/sctgdesk-1.2.4-i686.exe"<br>
/// OSXKey = "master/sctgdesk-releases/sctgdesk-1.2.4.dmg"<br>
/// OSXArm64Key = "master/sctgdesk-releases/sctgdesk-1.2.4.dmg"<br>
/// IOSKey = "master/sctgdesk-releases/sctgdesk-1.2.4.ipa"<br>
/// </pre>
///
#[openapi(tag = "software")]
#[get(
    "/api/software/client-download-link/<key>",
    format = "application/json"
)]
async fn software(key: &str) -> Result<Json<SoftwareResponse>, status::NotFound<()>> {
    log::debug!("software");
    Ok(Json(SoftwareResponse {
        url: signed_client_url(key).await?,
    }))
}

/// Signed download link of the newest client of a platform (`w64`, `w32`, `osx`, `osx-arm64`, `ios`).
async fn signed_client_url(key: &str) -> Result<String, status::NotFound<()>> {
    let config = get_s3_config_file().await.map_err(|e| {
        log::error!("cannot read the S3 configuration: {}", e);
        status::NotFound(())
    })?;
    let template = match key {
        "osx" => config.s3config.osxkey.clone(),
        "osx-arm64" => config.s3config.osxarm64_key.clone(),
        "w64" => config.s3config.windows64_key.clone(),
        "w32" => config.s3config.windows32_key.clone(),
        "ios" => config.s3config.ioskey.clone(),
        _ => return Err(status::NotFound(())),
    };
    get_latest_signed_release_url(config, template.as_str())
        .await
        .map_err(|e| {
            log::error!("cannot get the download link of {}: {}", key, e);
            status::NotFound(())
        })
}

/// Download the newest client of a platform
///
/// Redirects to a freshly signed S3 link, so the address can be opened at any time, unlike the signed link of
/// `client-download-link/<key>`, which expires. The update card of the clients opens it.
///
/// # Arguments
///
/// * `key` - `w64` and `w32` (Windows 64 and 32 bits), `osx` (Mac with an Intel processor), `osx-arm64`
///   (Mac with Apple Silicon) or `ios`
#[openapi(tag = "software")]
#[get("/api/software/download/<key>")]
async fn software_download_client(key: &str) -> Result<Redirect, status::NotFound<()>> {
    log::debug!("software_download_client");
    Ok(Redirect::temporary(signed_client_url(key).await?))
}

/// # Retrieve the server version
///
/// This function is an API endpoint that retrieves the version of the server.
/// It is tagged with "software" for OpenAPI documentation.
///
/// ## Returns
///
/// If successful, this function returns a `Json<SoftwareVersionResponse>` object containing the version of the server.
#[openapi(tag = "software")]
#[get("/api/software/version/server", format = "application/json")]
async fn software_version() -> Json<SoftwareVersionResponse> {
    log::debug!("software_version");
    let version = env::var("MAIN_PKG_VERSION").unwrap();
    let response = SoftwareVersionResponse {
        server: Some(version),
        client: Some(extract_version().await.unwrap_or("0.0.0".to_string())),
    };
    Json(response)
}

/// # Retrieve the client version
///
/// This function is an API endpoint that retrieves the version of the client.
/// It copies the GitHub method of retrieving the latest release version.
/// It is tagged with "software" for OpenAPI documentation.
///
/// It can be used by replacing the check_software_update() from the client.
/// You can find the client code at rustdesk/src/common.rs
/// ## Returns
///
/// Returns in the location header the URL of the latest release.
/// something like https://api-server/api/releases/tag/1.2.6
///
/// ## Example
///
/// It is easy to modify the client code to use this API endpoint.
/// this is how we can modify the client code to use this API endpoint.
///
/// <pre>
///     // see <a href='https://github.com/sctg-development/sctgdesk/blob/481d3516fef1daa145d8044594187cb11959f8be/src/common.rs#L953L972'>Sample modification on github</a><br>
///     let url=format!("{}/api/software/releases/latest",get_api_server("".to_owned(), "".to_owned())).to_owned();<br>
///     log::info!("URL for checking software updates: {}", url);<br>
/// </pre>
#[openapi(tag = "software")]
#[get("/api/software/releases/latest")]
async fn software_releases_latest(request: ExtendedRequest) -> Redirect {
    log::debug!("software_releases_latest");
    let headers = request.headers;
    let host = get_host(headers);
    let version = extract_version()
        .await
        .map_err(|e| status::NotFound(Box::new(e)));
    if version.is_err() {
        return Redirect::to(format!("{}/api/software/releases/tag/0.0.0", host));
    }
    let version = version.unwrap();
    let url = format!("{}/api/software/releases/tag/{}", host, version);
    Redirect::to(url)
}

/// # Check for a newer client (RustDesk protocol)
///
/// This is what current RustDesk clients send to `https://api.rustdesk.com/version/latest`: a POST
/// with the platform, the architecture and a device fingerprint. The fingerprint and the rest of
/// the body are ignored and never logged. The answer carries the URL of the latest release; the
/// client takes the version from the last segment of that URL.
///
/// Upstream builds that are branded as a custom client skip this check, so a client built with
/// `client/` points at this endpoint instead (see the client patches).
#[openapi(tag = "software")]
#[post("/api/software/version/latest", format = "json", data = "<_body>")]
async fn software_version_latest(
    request: ExtendedRequest,
    _body: Json<serde_json::Value>,
) -> Json<SoftwareResponse> {
    log::debug!("software_version_latest");
    let host = get_host(request.headers);
    let version = extract_version().await.unwrap_or("0.0.0".to_string());
    Json(SoftwareResponse {
        url: format!("{}/api/software/releases/tag/{}", host, version),
    })
}

/// # Simulate GitHub API for releases
///
/// This function is an API endpoint that simulates the GitHub API for releases.
///
/// ## Parameters
///
/// - `version`: The version of the release.
///
/// ## Returns
///
/// Returns a `Json<SoftwareVersionResponse>` object containing the version of the release.
#[openapi(tag = "software")]
#[get("/api/software/releases/tag/<version>")]
async fn software_releases_tag(
    version: &str,
) -> Result<Json<SoftwareVersionResponse>, status::NotFound<()>> {
    log::debug!("software_releases_tag");
    let response = SoftwareVersionResponse {
        server: None,
        client: Some(version.to_string()),
    };
    Ok(Json(response))
}

/// # Redirect to the software download page
///
/// This function is an API endpoint that redirects to the software download page.
/// You must set the `Page` key in the `s3config` of the S3 configuration file.
///
#[openapi(tag = "software")]
#[get("/api/software/download")]
async fn software_download() -> Redirect {
    let url = get_software_download_page()
        .await
        .unwrap_or("https://github.com/sctg-development/sctgdesk".to_string());
    Redirect::to(url)
}
/// # List the rules
///
/// This function is an API endpoint that lists the rules attached to a shared address book.
/// It is tagged with "address book" for OpenAPI documentation.
///
/// ## Parameters
///
/// - `current`: The current page number for pagination. This parameter is currently unused.
///
/// - `pageSize`: The number of items per page for pagination. This parameter is currently unused.
///
/// - `ab`: The identifier of the shared address book.
///
/// ## Returns
///
/// If successful, this function returns a `Json<AbRulesResponse>` object containing the rules for the address book.  <br>
/// If the address book does not exist or the user is not authorized to access it, this function returns a `status::Unauthorized` error.  <br>
///
/// ## Errors
///
/// This function will return an error if the system is in maintenance mode, or if the address book does not exist or the user is not authorized to access it.
///
#[openapi(tag = "address book")]
#[get("/api/ab/rules?<current>&<pageSize>&<ab>", format = "application/json")]
async fn ab_rules(
    state: &State<ApiState>,
    user: AuthenticatedUser,
    current: u32,
    #[allow(unused_variables)] pageSize: u32,
    ab: &str,
) -> Result<Json<AbRulesResponse>, status::Custom<()>> {
    if state.ab_access(&user.info, ab).await < 3 {
        return Err(forbidden());
    }
    state.check_maintenance().await;
    let current = if current < 1 { 0 } else { current - 1 };
    let rules = state.get_ab_rules(current, pageSize, ab).await;
    if rules.is_none() {
        return Err(status::Custom(Status::Unauthorized, ()));
    }
    let rules = rules.unwrap();
    let response = AbRulesResponse {
        msg: "success".to_string(),
        total: rules.len() as u32,
        data: rules,
    };
    Ok(Json(response))
}

/// # Add a Rule
///
/// This function is an API endpoint that adds a new rule to a shared address book.
/// It is tagged with "address book" for OpenAPI documentation.
///
/// ## Parameters
///
/// - `request`: The request containing the details of the rule to be added.
///
/// ## Returns
///
/// If successful, this function returns an `ActionResponse::Empty` indicating that the rule was successfully added. <br>
/// If the system is in maintenance mode, this function returns a `status::Unauthorized` error.
///
/// ## Errors
///
/// This function will return an error if the system is in maintenance mode.
#[openapi(tag = "address book")]
#[post("/api/ab/rule", format = "application/json", data = "<request>")]
async fn ab_rule_add(
    state: &State<ApiState>,
    _user: AuthenticatedAdmin,
    request: Json<AbRuleAddRequest>,
) -> Result<ActionResponse, status::Unauthorized<()>> {
    state.check_maintenance().await;
    let rule = AbRule {
        guid: request.0.guid,
        user: request.0.user,
        group: request.0.group,
        rule: request.0.rule,
    };
    state.add_ab_rule(rule).await;
    Ok(ActionResponse::Empty)
}

/// # Delete a Rule
///
/// This function is an API endpoint that deletes a rule from a shared address book.
/// It is tagged with "address book" for OpenAPI documentation.
///
/// ## Parameters
///
/// - `request`: The request containing the GUID of the rule to be deleted.
///
/// ## Returns
///
/// If successful, this function returns an `ActionResponse::Empty` indicating that the rule was successfully deleted. <br>
/// If the system is in maintenance mode, this function returns a `status::Unauthorized` error.
///
/// ## Errors
///
/// This function will return an error if the system is in maintenance mode.
#[openapi(tag = "address book")]
#[delete("/api/ab/rule", format = "application/json", data = "<request>")]
async fn ab_rule_delete(
    state: &State<ApiState>,
    _user: AuthenticatedAdmin,
    request: Json<AbRuleDeleteRequest>,
) -> Result<ActionResponse, status::Unauthorized<()>> {
    state.check_maintenance().await;
    let rule = request.0.guid;
    state.delete_ab_rule(rule.as_str()).await;
    Ok(ActionResponse::Empty)
}

/// # Add shared profile
///
/// This function is an API endpoint that adds a shared profile to an address book.
/// It is tagged with "address book" for OpenAPI documentation.
///
/// ## Parameters
///
/// - `request`: A JSON object containing the shared profile to be added.
///
/// ## Returns
///
/// If successful, this function returns a `Json<AbSharedProfilesResponse>` object containing the shared profiles in the address book.  <br>
#[openapi(tag = "address book")]
#[post("/api/ab/shared/add", format = "application/json", data = "<request>")]
async fn ab_shared_add(
    state: &State<ApiState>,
    user: AuthenticatedAdmin,
    request: Json<AbSharedAddRequest>,
) -> Result<Json<AbSharedProfilesResponse>, status::Unauthorized<()>> {
    state.check_maintenance().await;
    let name = request.0.name;
    let note = request.0.note;
    let owner = guid_into_uuid(user.info.user_id.clone()).unwrap();
    let ab_uuid = state
        .add_shared_address_book(name.as_str(), owner.as_str())
        .await;
    if ab_uuid.is_none() {
        return Err(status::Unauthorized::<()>(()));
    }
    let ab_uuid = ab_uuid.unwrap();
    let shared_profile = AbProfile {
        guid: ab_uuid,
        name: name,
        owner: owner,
        rule: 3,
        note: note,
        ..Default::default()
    };
    let mut ab_shared_profiles = AbSharedProfilesResponse::default();
    ab_shared_profiles.data.push(shared_profile);
    Ok(Json(ab_shared_profiles))
}

/// # Delete shared profiles
///
/// This function is an API endpoint that deletes shared profiles from an address book.
/// It is tagged with "address book" for OpenAPI documentation.
///
/// ## Parameters
///
/// - `request`: A JSON object containing an array of shared profile GUIDs to be deleted.
///
/// ## Returns
///
/// If successful, this function returns an `ActionResponse::Empty` object.
#[openapi(tag = "address book")]
#[delete("/api/ab/shared", format = "application/json", data = "<request>")]
async fn ab_shared_delete(
    state: &State<ApiState>,
    _user: AuthenticatedAdmin,
    request: Json<Vec<String>>,
) -> Result<ActionResponse, status::Unauthorized<()>> {
    state.check_maintenance().await;
    let shared_profiles_to_delete = request.0;
    state
        .delete_shared_address_books(shared_profiles_to_delete)
        .await;
    Ok(ActionResponse::Empty)
}

/// # Update shared profile name
///
/// This function is an API endpoint that updates the name of a shared profile in an address book.
/// It is tagged with "address book" for OpenAPI documentation.
///
/// ## Parameters
///
/// - `request`: A JSON object containing the updated shared profile information.
///
/// ## Returns
///
/// If successful, this function returns a `Json<AbSharedProfilesResponse>` object containing the updated shared profile information.
#[openapi(tag = "address book")]
#[put(
    "/api/ab/shared/update/profile",
    format = "application/json",
    data = "<request>"
)]
async fn ab_shared_name(
    state: &State<ApiState>,
    user: AuthenticatedAdmin,
    request: Json<AbSharedNameRequest>,
) -> Result<Json<AbSharedProfilesResponse>, status::Unauthorized<()>> {
    state.check_maintenance().await;
    let shared_profile = request.0;
    let name = shared_profile.name.expect("Currently name is required");
    state
        .update_shared_address_book(shared_profile.guid.as_str(), name.as_str())
        .await;
    let shared_profiles = state.get_shared_address_books(user.info.user_id).await;
    let mut ab_shared_profiles = AbSharedProfilesResponse::default();
    for ab in shared_profiles.expect("shared_profiles is None") {
        let address_book = AbProfile {
            guid: ab.ab,
            name: ab.name.unwrap_or("".to_string()),
            owner: guid_into_uuid(ab.owner.expect("Invalid owner")).expect("Invalid GUID"),
            rule: 3,
            ..Default::default()
        };
        ab_shared_profiles.data.push(address_book);
    }
    Ok(Json(ab_shared_profiles))
}

async fn webconsole_index_multi() -> Redirect {
    Redirect::to(uri!("/ui/"))
}

#[openapi(tag = "webconsole")]
#[get("/index.html")]
async fn webconsole_index_html() -> Redirect {
    webconsole_index_multi().await
}

#[openapi(tag = "webconsole")]
#[get("/")]
async fn webconsole_index() -> Redirect {
    webconsole_index_multi().await
}

/// The web console, compressed by `build.rs` (every file of `web/console/dist` is here as `<path>.gz`).
const STATIC_DIR: Dir = include_dir!("$OUT_DIR/ui");
/// The JavaScript of the API documentation, compressed by `build.rs`.
const RAPIDOC_JS_GZ: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/rapidoc.min.js.gz"));

/// Whether the client accepts gzip-compressed answers (`Accept-Encoding`, honouring `gzip;q=0`).
struct AcceptsGzip(bool);

#[async_trait]
impl<'r> rocket::request::FromRequest<'r> for AcceptsGzip {
    type Error = std::convert::Infallible;

    async fn from_request(request: &'r Request<'_>) -> rocket::request::Outcome<Self, Self::Error> {
        let accepts = request.headers().get("Accept-Encoding").any(|value| {
            value.split(',').any(|coding| {
                let mut parts = coding.split(';').map(str::trim);
                parts
                    .next()
                    .is_some_and(|name| name.eq_ignore_ascii_case("gzip"))
                    && !parts.any(|param| matches!(param, "q=0" | "q=0.0" | "q=0.00" | "q=0.000"))
            })
        });
        rocket::request::Outcome::Success(AcceptsGzip(accepts))
    }
}

/// A static file: its bytes, its type, and whether the bytes are gzip-compressed (then the answer says so).
#[derive(Debug)]
struct StaticFileResponse {
    body: Vec<u8>,
    content_type: ContentType,
    gzip: bool,
}

impl StaticFileResponse {
    /// A file served as it is.
    fn plain(body: Vec<u8>, content_type: ContentType) -> Self {
        Self {
            body,
            content_type,
            gzip: false,
        }
    }

    /// A file embedded compressed: sent as is to a client that accepts gzip, decompressed for the others.
    fn from_gzip(compressed: &[u8], content_type: ContentType, accepts_gzip: bool) -> Option<Self> {
        if accepts_gzip {
            return Some(Self {
                body: compressed.to_vec(),
                content_type,
                gzip: true,
            });
        }
        let mut body = Vec::new();
        flate2::read::GzDecoder::new(compressed)
            .read_to_end(&mut body)
            .ok()?;
        Some(Self::plain(body, content_type))
    }
}

#[async_trait]
impl<'r> Responder<'r, 'r> for StaticFileResponse {
    fn respond_to(self, _: &'r Request<'_>) -> rocket::response::Result<'static> {
        let mut response = Response::build();
        response
            .header(self.content_type)
            .header(Header {
                name: "Cache-Control".into(),
                value: "max-age=604800".into(), // 1 week
            })
            // the same address answers differently according to Accept-Encoding: caches must know
            .header(Header {
                name: "Vary".into(),
                value: "Accept-Encoding".into(),
            });
        if self.gzip {
            response.header(Header {
                name: "Content-Encoding".into(),
                value: "gzip".into(),
            });
        }
        response
            .sized_body(self.body.len(), Cursor::new(self.body))
            .ok()
    }
}

#[get("/js/sctgdesk-server.min.js")]
async fn openapi_snippet(gzip: AcceptsGzip) -> Option<StaticFileResponse> {
    StaticFileResponse::from_gzip(RAPIDOC_JS_GZ, ContentType::JavaScript, gzip.0)
}

#[get("/favicon.ico")]
async fn favicon() -> Redirect {
    Redirect::to(uri!("/ui/favicon.ico"))
}

/// Retrieves a static file from the webconsole/dist directory
///
/// # Arguments
///
/// * `path` - the path to the file relative to the webconsole/dist directory
///
/// # Returns
///
/// * `Some(StaticFileResponse)` if the file exists, containing the file data and content type
/// * `None` if the file does not exist
#[get("/ui/<path..>")]
async fn webconsole_vue(path: PathBuf, gzip: AcceptsGzip) -> Option<StaticFileResponse> {
    if env::var("VITE_DEVELOPMENT").is_ok() {
        let vite_base = env::var("VITE_DEVELOPMENT").unwrap_or("http://localhost:5173".to_string());
        let url = format!("{}/ui/{}", vite_base, path.to_str().unwrap_or(""));
        let response = reqwest::get(&url).await.unwrap();
        let content_type = response
            .headers()
            .get("content-type")
            .unwrap()
            .to_str()
            .unwrap()
            .parse::<ContentType>()
            .unwrap();
        let bytes = response.bytes().await.unwrap();
        let response_content: Vec<u8> = bytes.iter().map(|byte| *byte).collect();
        let content = StaticFileResponse::plain(response_content, content_type);
        return Some(content);
    }

    // the files are embedded compressed (`<path>.gz`), their type is the one of the requested name
    let path = path.to_str().unwrap_or("");
    let embedded = |name: &str| STATIC_DIR.get_file(format!("{name}.gz"));
    let (name, file) = match embedded(path) {
        Some(file) => (path, file),
        // a path of the single-page application: the router of the browser handles it
        None => ("index.html", embedded("index.html")?),
    };
    let content_type = ContentType::from_extension(
        std::path::Path::new(name)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default(),
    )
    .unwrap_or(ContentType::Binary);
    StaticFileResponse::from_gzip(file.contents(), content_type, gzip.0)
}

/// The answer of `GET /api/backup`: the archive, never cached.
#[derive(Responder)]
#[response(content_type = "application/gzip")]
struct BackupDownload {
    body: Vec<u8>,
    disposition: Header<'static>,
    cache: Header<'static>,
}

impl rocket_okapi::response::OpenApiResponderInner for BackupDownload {
    fn responses(
        _generator: &mut rocket_okapi::gen::OpenApiGenerator,
    ) -> rocket_okapi::Result<rocket_okapi::okapi::openapi3::Responses> {
        use rocket_okapi::okapi::{
            map,
            openapi3::{MediaType, RefOr, Response, Responses, SchemaObject},
            schemars::schema::{InstanceType, SingleOrVec},
        };
        let binary = SchemaObject {
            instance_type: Some(SingleOrVec::Single(Box::new(InstanceType::String))),
            format: Some("binary".to_owned()),
            ..Default::default()
        };
        let plain = |description: &str| {
            RefOr::Object(Response {
                description: description.to_owned(),
                ..Default::default()
            })
        };
        Ok(Responses {
            responses: map! {
                "200".to_owned() => RefOr::Object(Response {
                    description: "The archive (`.tar.gz`): database, `oauth2.toml`, `s3config.toml`, key pair, `secret_key.txt` and `MANIFEST.txt`. It holds the private key of the server. Not cached; the file name is in `Content-Disposition`.".to_owned(),
                    content: map! {
                        "application/gzip".to_owned() => MediaType {
                            schema: Some(binary),
                            ..Default::default()
                        }
                    },
                    ..Default::default()
                }),
                "401".to_owned() => plain("No token, an invalid token, or a user who is not an administrator."),
                "404".to_owned() => plain("The server was not started with `--allow-remote-backup` (or `ALLOW_REMOTE_BACKUP=Y`)."),
                "500".to_owned() => plain("The backup could not be made; see the log of the server.")
            },
            ..Default::default()
        })
    }
}

/// # Download a backup
///
/// Only for an administrator, and only when `hbbs` runs with `--allow-remote-backup` (or `ALLOW_REMOTE_BACKUP=Y`);
/// otherwise the answer is 404. Returns a `.tar.gz` with a consistent copy of the database, `oauth2.toml`,
/// `s3config.toml`, the key pair and `secret_key.txt`. The archive holds the private key of the server. Each
/// download is logged with the name of the administrator.
#[openapi(tag = "backup")]
#[get("/api/backup")]
async fn backup_download(
    state: &State<ApiState>,
    admin: AuthenticatedAdmin,
) -> Result<BackupDownload, Status> {
    if !backup::is_enabled() {
        log::info!(
            "backup refused for {}: --allow-remote-backup is not set",
            admin.username
        );
        return Err(Status::NotFound);
    }
    match backup::build(state, env!("CARGO_PKG_VERSION")).await {
        Ok(b) => {
            log::warn!(
                "backup {} ({} bytes) downloaded by administrator {}",
                b.filename,
                b.bytes.len(),
                admin.username
            );
            Ok(BackupDownload {
                disposition: Header::new(
                    "Content-Disposition",
                    format!("attachment; filename=\"{}\"", b.filename),
                ),
                cache: Header::new("Cache-Control", "no-store"),
                body: b.bytes,
            })
        }
        Err(e) => {
            log::error!("backup failed for {}: {}", admin.username, e);
            Err(Status::InternalServerError)
        }
    }
}

/// Liveness probe: the process answers. No authentication, no database.
#[get("/livez")]
fn livez() -> &'static str {
    "ok"
}

/// Readiness probe: 200 when the database answers, 503 otherwise.
#[get("/readyz")]
async fn readyz(state: &State<ApiState>) -> status::Custom<&'static str> {
    if state.is_ready().await {
        status::Custom(Status::Ok, "ok")
    } else {
        status::Custom(Status::ServiceUnavailable, "database unavailable")
    }
}

#[cfg(test)]
mod settings_tests {
    use super::*;

    /// Only `http(s)` URLs with a host reach the console; placeholders are accepted.
    #[test]
    fn web_client_url_validation() {
        assert!(is_valid_web_client_url("https://web.example.org/"));
        assert!(is_valid_web_client_url("http://localhost:8080/index.html"));
        assert!(is_valid_web_client_url(
            "https://x.org/#id={id}&t={token}&u={user}"
        ));
        assert!(!is_valid_web_client_url("javascript:alert(1)"));
        assert!(!is_valid_web_client_url("rustdesk://abc"));
        assert!(!is_valid_web_client_url("not a url"));
        assert!(!is_valid_web_client_url("https://"));
        assert!(!is_valid_web_client_url(""));
    }

    /// Saving keeps the previous content in `.bak`, replaces the file and leaves no temporary file.
    #[test]
    fn atomic_write_keeps_a_backup() {
        let dir = std::env::temp_dir().join(format!("settings-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("oauth2.toml");
        let _ = std::fs::remove_file(&path);
        write_config_atomically(&path, "first").unwrap();
        assert!(
            !dir.join("oauth2.toml.bak").exists(),
            "nothing to back up the first time"
        );
        write_config_atomically(&path, "second").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "second");
        assert_eq!(
            std::fs::read_to_string(dir.join("oauth2.toml.bak")).unwrap(),
            "first"
        );
        assert!(!dir.join("oauth2.toml.tmp").exists());
    }

    /// Only the two known files can be edited; the validation is wired to the right validator.
    #[test]
    fn only_known_files_are_editable() {
        assert!(config_file_target("s3").is_some());
        assert!(config_file_target("oauth2").is_some());
        assert!(config_file_target("../etc/passwd").is_none());
        assert!(!validate_config_content("s3", "nonsense =").valid);
        assert!(validate_config_content("oauth2", "# empty").valid);
        assert!(validate_config_content("s3", s3software::CONFIG_TEMPLATE).valid);
    }

    /// The ID server is the host of the first relay server, IPv6 addresses keep their brackets.
    #[test]
    fn host_of_the_relay_server() {
        assert_eq!(host_without_port("rd.example.org:21117"), "rd.example.org");
        assert_eq!(host_without_port("rd.example.org"), "rd.example.org");
        assert_eq!(host_without_port("192.0.2.7:21117"), "192.0.2.7");
        assert_eq!(host_without_port("[2001:db8::1]:21117"), "[2001:db8::1]");
        assert_eq!(host_without_port("2001:db8::1"), "2001:db8::1");
    }

    /// The port of hbbs is kept when the clients cannot guess it.
    #[test]
    fn id_server_keeps_a_custom_port() {
        for port in ["", "21116"] {
            assert_eq!(
                id_server_address("rd.example.org:21117", port),
                "rd.example.org"
            );
        }
        assert_eq!(
            id_server_address("rd.example.org:21117", "31116"),
            "rd.example.org:31116"
        );
        assert_eq!(
            id_server_address("rd.example.org", "31116"),
            "rd.example.org:31116"
        );
        assert_eq!(
            id_server_address("[2001:db8::1]:21117", "31116"),
            "[2001:db8::1]:31116"
        );
        assert_eq!(
            id_server_address("2001:db8::1", "31116"),
            "[2001:db8::1]:31116"
        );
    }

    /// `-k` may hold a private key: only its public half is returned, and nothing that is not a key.
    #[test]
    fn a_private_key_never_leaves_the_server() {
        let secret: Vec<u8> = (0..64).collect();
        let private_key = BASE64_STANDARD.encode(&secret);
        let public_key = BASE64_STANDARD.encode(&secret[32..]);
        assert_eq!(
            public_half(&private_key).as_deref(),
            Some(public_key.as_str())
        );
        assert_eq!(
            public_half(&public_key).as_deref(),
            Some(public_key.as_str())
        );
        assert_eq!(
            public_half(&format!("{public_key}\n")).as_deref(),
            Some(public_key.as_str())
        );
        for not_a_key in ["", "not a key", "c2hvcnQ=", &private_key[..80]] {
            assert_eq!(public_half(not_a_key), None, "{not_a_key:?}");
        }
    }

    /// The settings decode the way the client decodes them (reverse, then URL-safe base64).
    #[test]
    fn client_config_string_round_trip() {
        let encoded = client_config_string(
            "rd.example.org",
            "rd.example.org:21117",
            "https://api.example.org",
            "G4XLyXsG76Fcu2IbsseXFv6toww8Xd76FnnIb9dnl6s=",
        );
        assert!(encoded
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'));
        let reversed: String = encoded.chars().rev().collect();
        let json = base64::prelude::BASE64_URL_SAFE_NO_PAD
            .decode(reversed)
            .unwrap();
        let value: serde_json::Value = serde_json::from_slice(&json).unwrap();
        assert_eq!(value["host"], "rd.example.org");
        assert_eq!(value["relay"], "rd.example.org:21117");
        assert_eq!(value["api"], "https://api.example.org");
        assert_eq!(value["key"], "G4XLyXsG76Fcu2IbsseXFv6toww8Xd76FnnIb9dnl6s=");
    }

    /// Only a page set by the administrator is offered, and only when it can safely be a link.
    #[test]
    fn download_page_of_the_administrator() {
        assert_eq!(
            custom_download_page(" https://desk.example.org/get ").as_deref(),
            Some("https://desk.example.org/get")
        );
        for page in [
            "",
            "https://github.com/rustdesk/rustdesk/releases/latest",
            "https://github.com/rustdesk/rustdesk/releases/latest/",
            "javascript:alert(1)",
            "desk.example.org",
            "https://",
        ] {
            assert_eq!(custom_download_page(page), None, "{page:?}");
        }
        // the page of the shipped file is the default one: a change there must be made here too
        let shipped = include_str!("../s3config.toml");
        let page = shipped
            .lines()
            .find_map(|l| l.strip_prefix("Page = "))
            .unwrap()
            .trim_matches('"');
        assert_eq!(custom_download_page(page), None);
    }

    /// Only a plain version is taken from the GitHub redirect.
    #[test]
    fn version_from_the_release_redirect() {
        let url = "https://github.com/rustdesk/rustdesk/releases/tag/1.5.5";
        assert_eq!(version_from_release_url(url).as_deref(), Some("1.5.5"));
        assert_eq!(
            version_from_release_url("https://github.com/o/r/releases/tag/1.4.0-beta/").as_deref(),
            Some("1.4.0-beta")
        );
        assert_eq!(
            version_from_release_url("https://github.com/o/r/releases"),
            None
        );
        assert_eq!(
            version_from_release_url("https://github.com/o/r/releases/tag/"),
            None
        );
        assert_eq!(
            version_from_release_url("https://github.com/o/r/releases/tag/1.5\"><x>"),
            None
        );
    }
}

/// End-to-end tests of `GET /api/login-options` (issue #105): a server without any OAuth2 provider must
/// still let the client display the password login page.
#[cfg(test)]
mod login_options_tests {
    use super::*;
    use rocket::local::asynchronous::Client;

    /// `OAUTH2_CONFIG_FILE` is process-wide, so the tests using it must not run concurrently.
    static ENV_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    const GITHUB_PROVIDER: &str = r#"
[[provider]]
provider = "Github"
authorization_url = "https://github.com/login/oauth/authorize"
token_exchange_url = "https://github.com/login/oauth/access_token"
app_id = "id"
app_secret = "secret"
scope = "read:user"
op_auth_string = "oidc/github"
op = "github"
"#;

    /// A scratch directory holding the oauth2 file and the sqlite database of one test.
    struct Sandbox {
        dir: PathBuf,
    }

    impl Sandbox {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "login-options-{}-{}-{}",
                name,
                std::process::id(),
                Uuid::new_v4()
            ));
            std::fs::create_dir_all(&dir).unwrap();
            Sandbox { dir }
        }

        fn oauth2_file(&self) -> PathBuf {
            self.dir.join("oauth2.toml")
        }

        fn write_oauth2(&self, content: &str) {
            std::fs::write(self.oauth2_file(), content).unwrap();
            env::set_var("OAUTH2_CONFIG_FILE", self.oauth2_file());
        }

        async fn client(&self) -> Client {
            let state = state::ApiState::new_with_db(self.dir.join("db.sqlite3")).await;
            let rocket = rocket::build()
                .manage(state)
                .mount("/", openapi_get_routes![login_options]);
            Client::tracked(rocket).await.unwrap()
        }
    }

    impl Drop for Sandbox {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    async fn get_options(client: &Client) -> (Status, String) {
        let response = client
            .get("/api/login-options")
            .header(ContentType::JSON)
            .dispatch()
            .await;
        let status = response.status();
        (status, response.into_string().await.unwrap_or_default())
    }

    /// The exact situation of the issue: the console saved a file with only a comment.
    #[rocket::async_test]
    async fn comment_only_file_returns_an_empty_list() {
        let _guard = ENV_LOCK.lock().await;
        let sandbox = Sandbox::new("comment");
        sandbox.write_oauth2("# No oauth2 provider configured.\n");
        let client = sandbox.client().await;

        let (status, body) = get_options(&client).await;
        assert_eq!(status, Status::Ok, "body: {body}");
        assert_eq!(body, "[]");
    }

    /// Other ways of having "no provider" must behave the same way.
    #[rocket::async_test]
    async fn every_empty_flavour_returns_an_empty_list() {
        let _guard = ENV_LOCK.lock().await;
        for content in ["", "\n\n", "   \n# comment\n", "provider = []\n"] {
            let sandbox = Sandbox::new("flavour");
            sandbox.write_oauth2(content);
            let client = sandbox.client().await;

            let (status, body) = get_options(&client).await;
            assert_eq!(status, Status::Ok, "content {content:?}, body: {body}");
            assert_eq!(body, "[]", "content {content:?}");
        }
    }

    /// First start: the default file is written and served (it ships one sample Dex provider).
    #[rocket::async_test]
    async fn missing_file_is_created_with_the_default_content() {
        let _guard = ENV_LOCK.lock().await;
        let sandbox = Sandbox::new("missing");
        env::set_var("OAUTH2_CONFIG_FILE", sandbox.oauth2_file());
        assert!(!sandbox.oauth2_file().exists());
        let client = sandbox.client().await;

        let (status, body) = get_options(&client).await;
        assert_eq!(status, Status::Ok, "body: {body}");
        assert_eq!(body, r#"["oidc/dex"]"#);
        assert!(
            sandbox.oauth2_file().exists(),
            "the default file is created"
        );
    }

    /// A broken file must not take the login page down either (it is logged instead).
    #[rocket::async_test]
    async fn malformed_file_returns_an_empty_list() {
        let _guard = ENV_LOCK.lock().await;
        let sandbox = Sandbox::new("malformed");
        sandbox.write_oauth2("[[provider]\nx");
        let client = sandbox.client().await;

        let (status, body) = get_options(&client).await;
        assert_eq!(status, Status::Ok, "body: {body}");
        assert_eq!(body, "[]");
    }

    /// Regression guard: configured providers are still listed.
    #[rocket::async_test]
    async fn configured_provider_is_listed() {
        let _guard = ENV_LOCK.lock().await;
        let sandbox = Sandbox::new("configured");
        sandbox.write_oauth2(GITHUB_PROVIDER);
        let client = sandbox.client().await;

        let (status, body) = get_options(&client).await;
        assert_eq!(status, Status::Ok, "body: {body}");
        assert_eq!(body, r#"["oidc/github"]"#);
    }

    /// The console clears the providers, then adds one again: the empty answer must not be cached.
    #[rocket::async_test]
    async fn empty_answer_is_not_cached() {
        let _guard = ENV_LOCK.lock().await;
        let sandbox = Sandbox::new("not-cached");
        sandbox.write_oauth2("# No oauth2 provider configured.\n");
        let client = sandbox.client().await;

        let (_, body) = get_options(&client).await;
        assert_eq!(body, "[]");

        sandbox.write_oauth2(GITHUB_PROVIDER);
        let (status, body) = get_options(&client).await;
        assert_eq!(status, Status::Ok);
        assert_eq!(body, r#"["oidc/github"]"#);
    }

    /// Repeated calls on an empty configuration keep answering 200 (no poisoned lock, no panic).
    #[rocket::async_test]
    async fn repeated_calls_stay_successful() {
        let _guard = ENV_LOCK.lock().await;
        let sandbox = Sandbox::new("repeat");
        sandbox.write_oauth2("");
        let client = sandbox.client().await;

        for _ in 0..5 {
            let (status, body) = get_options(&client).await;
            assert_eq!(status, Status::Ok);
            assert_eq!(body, "[]");
        }
    }
}

/// End-to-end tests of `GET /api/peers` (issue #124): RustDesk desktop clients filter the Groups
/// tab by `user_name` and `device_group_name`, so the endpoint must return those fields.
#[cfg(test)]
mod peers_api_tests {
    use super::*;
    use rocket::http::Header;
    use rocket::local::asynchronous::Client;

    #[rocket::async_test]
    async fn peers_endpoint_returns_user_and_device_group_name() {
        let dir = std::env::temp_dir().join(format!(
            "peers-api-{}-{}",
            std::process::id(),
            Uuid::new_v4()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("db.sqlite3");

        let state = state::ApiState::new_with_db(&db_path).await;
        state
            .add_user(AddUserRequest {
                name: "bob".into(),
                password: "pw-bob".into(),
                confirm_password: "pw-bob".into(),
                email: "bob@example.org".into(),
                is_admin: false,
                group_name: "Default".into(),
            })
            .await;

        let (_, token) = state
            .user_login(
                &"bob".to_string(),
                UserPasswordInfo::from_password("pw-bob"),
                false,
            )
            .await
            .expect("bob login");

        // Insert a peer via SQLite and assign ownership via login, mirroring real client flow.
        {
            let pool = sqlx::SqlitePool::connect(&format!("sqlite://{}", db_path.display()))
                .await
                .unwrap();
            sqlx::query(
                r#"INSERT INTO peer (guid, id, uuid, pk, status, note, info)
                   VALUES (?, '200000001', ?, X'00', 1, 'Bob desktop', '{"hostname":"bob-pc"}')"#,
            )
            .bind(Uuid::new_v4().as_bytes().to_vec())
            .bind(Uuid::new_v4().as_bytes().to_vec())
            .execute(&pool)
            .await
            .unwrap();
        }
        state.record_device_login("bob", "200000001").await;

        let rocket = rocket::build()
            .manage(state)
            .mount("/", openapi_get_routes![peers]);
        let client = Client::tracked(rocket).await.unwrap();

        let response = client
            .get("/api/peers?current=1&pageSize=100&accessible&status=1")
            .header(ContentType::JSON)
            .header(Header::new(
                "Authorization",
                format!("Bearer {}", token.to_base64()),
            ))
            .dispatch()
            .await;

        assert_eq!(response.status(), Status::Ok);
        let body: serde_json::Value =
            serde_json::from_str(&response.into_string().await.unwrap()).unwrap();
        let data = body["data"].as_array().expect("data array");
        assert_eq!(data.len(), 1);
        assert_eq!(data[0]["id"], "200000001");
        assert_eq!(data[0]["user_name"], "bob");
        assert_eq!(data[0]["device_group_name"], "Default");
        assert_eq!(data[0]["note"], "Bob desktop");
        assert_eq!(data[0]["info"]["device_name"], "bob-pc");
        assert_eq!(data[0]["info"]["hostname"], "bob-pc");
        assert!(!data[0]["user"].as_str().unwrap_or_default().is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
