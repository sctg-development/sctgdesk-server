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
use core::str;
use std::{future::Future, pin::Pin};

use serde::Deserialize;
use url::form_urlencoded;

use crate::{
    errors::Oauth2Error,
    oauth_provider::{request_token, OAuthProvider, OAuthProviderFactory, OAuthResponse},
    Provider, ProviderConfig,
};

pub struct GithubProvider {
    provider_config: ProviderConfig,
}

#[derive(Debug, Deserialize)]
pub struct GithubTokenResponse {
    pub access_token: String,
    pub token_type: String,
    pub scope: String,
}

#[derive(Debug, serde::Deserialize, serde::Serialize)]
pub struct GithubUser {
    pub login: String,
    pub id: u64,
    pub node_id: String,
    pub avatar_url: String,
    pub gravatar_id: String,
    pub url: String,
    pub html_url: String,
    pub followers_url: String,
    pub following_url: String,
    pub gists_url: String,
    pub starred_url: String,
    pub subscriptions_url: String,
    pub organizations_url: String,
    pub repos_url: String,
    pub events_url: String,
    pub received_events_url: String,
    #[serde(rename = "type")]
    pub type_: String,
    pub site_admin: bool,
    pub name: Option<String>,
    pub company: Option<String>,
    pub blog: String,
    pub location: Option<String>,
    pub email: Option<String>,
    pub hireable: Option<bool>,
    pub bio: Option<String>,
    pub twitter_username: Option<String>,
    pub notification_email: Option<String>,
    pub public_repos: u64,
    pub public_gists: u64,
    pub followers: u64,
    pub following: u64,
    pub created_at: String,
    pub updated_at: String,
    pub private_gists: u64,
    pub total_private_repos: u64,
    pub owned_private_repos: u64,
    pub disk_usage: u64,
    pub collaborators: u64,
    pub two_factor_authentication: bool,
    pub plan: Plan,
}

#[derive(Debug, serde::Deserialize, serde::Serialize)]
pub struct Plan {
    pub name: String,
    pub space: u64,
    pub collaborators: u64,
    pub private_repos: u64,
}

/// One entry of `GET https://api.github.com/user/emails`.
#[derive(Debug, serde::Deserialize)]
struct GithubEmail {
    email: String,
    primary: bool,
    verified: bool,
}

/// Keeps the verified addresses of a GitHub account, the primary one first.
///
/// The order matters: the first address that matches a local account wins.
fn verified_addresses(mut emails: Vec<GithubEmail>) -> Vec<String> {
    // A stable sort on "not primary" moves the primary address to the front
    emails.sort_by_key(|entry| !entry.primary);
    emails
        .into_iter()
        .filter(|entry| entry.verified)
        .map(|entry| entry.email)
        .collect()
}

/// Asks GitHub for every verified address of the signed-in account.
///
/// # Arguments
/// * `access_token` - token of the sign-in
/// * `public_email` - address of the public profile, if any
///
/// # Returns
/// The verified addresses. Listing them needs the `user:email` scope; without it only the public
/// address is returned, which GitHub lets people choose among their verified addresses only.
async fn fetch_verified_emails(access_token: &str, public_email: Option<String>) -> Vec<String> {
    let listed = async {
        reqwest::Client::new()
            .get("https://api.github.com/user/emails")
            .header("Accept", "application/json")
            .header(
                "User-Agent",
                format!("SCTGDesk/{}", env!("CARGO_PKG_VERSION")),
            )
            .bearer_auth(access_token)
            .send()
            .await?
            .error_for_status()?
            .json::<Vec<GithubEmail>>()
            .await
    }
    .await;
    match listed {
        Ok(emails) => verified_addresses(emails),
        Err(e) => {
            log::warn!(
                "Cannot list the Github addresses, is `user:email` in `scope`? {}",
                e.without_url()
            );
            public_email.into_iter().collect()
        }
    }
}

impl OAuthProviderFactory for GithubProvider {
    fn new() -> Self {
        let provider_config = Self::get_provider_config(Provider::Github);
        Self { provider_config }
    }
}
impl OAuthProvider for GithubProvider {
    fn get_redirect_url(&self, callback_url: &str, state: &str) -> String {
        let redirect_url =
            form_urlencoded::byte_serialize(callback_url.as_bytes()).collect::<String>();
        let scope = form_urlencoded::byte_serialize(self.provider_config.scope.as_bytes())
            .collect::<String>();
        let state = form_urlencoded::byte_serialize(state.as_bytes()).collect::<String>();

        format!(
            "{}?client_id={}&redirect_uri={}&scope={}&state={}&allow_signup=true",
            self.provider_config.authorization_url,
            self.provider_config.app_id,
            redirect_url,
            scope,
            state
        )
    }

    fn exchange_code(
        &self,
        code: &str,
        callback_url: &str,
    ) -> Pin<Box<dyn Future<Output = Result<OAuthResponse, Oauth2Error>> + Send + Sync>> {
        let code = code.to_string();
        let callback_url = callback_url.to_string();
        let provider_config = self.provider_config.clone();

        Box::pin(async move {
            let request = reqwest::Client::new()
                .post(provider_config.token_exchange_url.as_str())
                .header("Accept", "application/json");
            let body_text = request_token(
                request,
                &[
                    ("code", &code),
                    ("redirect_uri", &callback_url),
                    ("client_id", &provider_config.app_id),
                    ("client_secret", &provider_config.app_secret),
                ],
            )
            .await?;
            // GitHub reports a refused code with HTTP 200 and an `error` field instead of a token
            let body: GithubTokenResponse = serde_json::from_str(&body_text).map_err(|_| {
                log::warn!("Github refused the authorization code: {body_text}");
                Oauth2Error::ExchangeCodeError
            })?;

            // Get the user info with:
            // Authorization: Bearer OAUTH-TOKEN
            // GET https://api.github.com/user
            let response = reqwest::Client::new()
                .get("https://api.github.com/user")
                .header("Accept", "application/json")
                .header(
                    "User-Agent",
                    format!("SCTGDesk/{}", env!("CARGO_PKG_VERSION")),
                )
                .header("Authorization", format!("Bearer {}", body.access_token))
                .send()
                .await
                .map_err(|_| Oauth2Error::ExchangeCodeError)?;

            let user_info_text = response
                .text()
                .await
                .map_err(|_| Oauth2Error::ExchangeCodeError)?;
            log::debug!("User info:\n {}", user_info_text);
            let user_info: GithubUser = serde_json::from_str(&user_info_text).map_err(|e| {
                log::debug!("Failed to deserialize Github user info\nGithub probably changed its json response\nYou may need to correct the struct GithubUser: {}", e);
                Oauth2Error::ExchangeCodeError
            })?;

            let verified_emails = fetch_verified_emails(&body.access_token, user_info.email).await;
            Ok(OAuthResponse {
                access_token: body.access_token,
                username: user_info.login,
                verified_emails,
            })
        })
    }

    fn get_provider_type(&self) -> Provider {
        Provider::Github
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Unverified addresses are dropped and the primary one is tried first.
    #[test]
    fn verified_addresses_start_with_the_primary_one() {
        let emails: Vec<GithubEmail> = serde_json::from_str(
            r#"[{"email":"b@example.org","primary":false,"verified":true},
                {"email":"x@example.org","primary":false,"verified":false},
                {"email":"a@example.org","primary":true,"verified":true}]"#,
        )
        .unwrap();
        assert_eq!(
            verified_addresses(emails),
            ["a@example.org", "b@example.org"]
        );
    }
}
