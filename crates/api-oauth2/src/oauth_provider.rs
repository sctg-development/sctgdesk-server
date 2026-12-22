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
use crate::{
    errors::Oauth2Error, get_providers_config_file, get_providers_config_from_file, Provider,
    ProviderConfig, TokenResponse,
};
use base64::prelude::{Engine as _, BASE64_URL_SAFE_NO_PAD};
use std::{future::Future, pin::Pin};

/// What a provider tells about the person who signed in.
pub struct OAuthResponse {
    /// Token of the provider; only its presence matters to the rest of the server.
    pub access_token: String,
    /// Display name or login. The person usually chooses it freely, so it must never be used to
    /// find an existing account: it only names an account that has to be created.
    pub username: String,
    /// Addresses the provider vouches for, the primary one first. They are the only link between
    /// the provider account and a local account.
    pub verified_emails: Vec<String>,
}
pub trait OAuthProviderFactory {
    fn new() -> Self;
    /// Get the provider config for the given provider name
    ///
    /// # Arguments
    /// * `provider_name` - The name of the provider
    ///
    /// # Returns
    /// The provider config
    fn get_provider_config(tprovider: Provider) -> ProviderConfig {
        let provider_config = get_providers_config_from_file(get_providers_config_file().as_str());
        provider_config
            .iter()
            .find(|&provider| provider.provider == tprovider)
            .expect("Provider not found")
            .clone()
    }
}

pub trait OAuthProvider: Send + Sync {
    /// Get redirect url for the provider
    ///
    /// # Arguments
    /// * `callback_url` - The callback url
    /// * `state` - The state code
    ///
    /// # Returns  
    /// The redirect url
    fn get_redirect_url(&self, callback_url: &str, state: &str) -> String;
    fn exchange_code(
        &self,
        code: &str,
        callback_url: &str,
    ) -> Pin<Box<dyn Future<Output = Result<OAuthResponse, Oauth2Error>> + Send + Sync>>;

    /// Get the provider type
    fn get_provider_type(&self) -> Provider;
}

/// Sends an authorization code (or any token request) to the token endpoint of a provider.
///
/// Every provider goes through here so that the form is encoded exactly once: `.form()` does the
/// percent-encoding, and encoding a value beforehand corrupts codes that contain reserved
/// characters, such as the `4/0A...` codes of Google (issue #118).
///
/// # Arguments
/// * `request` - the prepared request, with the headers specific to the provider
/// * `form` - the raw, unencoded fields of the request body
///
/// # Returns
/// The body of a successful answer. Any failure is logged, because the user only ever sees
/// `ERROR`, and is returned as [`Oauth2Error::ExchangeCodeError`]. The form is never logged since
/// it holds the client secret.
pub(crate) async fn request_token(
    request: reqwest::RequestBuilder,
    form: &[(&str, &str)],
) -> Result<String, Oauth2Error> {
    let response = request.form(form).send().await.map_err(|e| {
        // The URL is dropped from the message because it may carry credentials
        log::warn!("OAuth2 token request failed: {}", e.without_url());
        Oauth2Error::ExchangeCodeError
    })?;
    let status = response.status();
    let body = response.text().await.map_err(|e| {
        log::warn!("OAuth2 token answer unreadable: {}", e.without_url());
        Oauth2Error::ExchangeCodeError
    })?;
    if !status.is_success() {
        // A refusal holds an error code and its description, no token
        log::warn!("OAuth2 token endpoint answered HTTP {status}: {body}");
        return Err(Oauth2Error::ExchangeCodeError);
    }
    Ok(body)
}

/// Exchanges an authorization code with an OpenID Connect provider and reads its ID token.
///
/// # Arguments
/// * `config` - configuration of the provider
/// * `code` - authorization code, as received by the callback after URL decoding
/// * `callback_url` - redirect URI used for the authorization request
/// * `secret_in_body` - also send `client_secret` in the form, next to the `Basic` header
///
/// # Returns
/// The signed-in identity, or an error when the exchange fails or the answer has no usable ID token.
pub(crate) async fn exchange_oidc_code(
    config: &ProviderConfig,
    code: &str,
    callback_url: &str,
    secret_in_body: bool,
) -> Result<OAuthResponse, Oauth2Error> {
    let mut form = vec![
        ("grant_type", "authorization_code"),
        ("code", code),
        ("redirect_uri", callback_url),
        ("client_id", config.app_id.as_str()),
    ];
    if secret_in_body {
        form.push(("client_secret", config.app_secret.as_str()));
    }
    let request = reqwest::Client::new()
        .post(config.token_exchange_url.as_str())
        .basic_auth(&config.app_id, Some(&config.app_secret));
    let body = request_token(request, &form).await?;

    let token: TokenResponse = serde_json::from_str(&body).map_err(|e| {
        log::warn!("OAuth2 token answer not understood: {e}");
        Oauth2Error::ExchangeCodeError
    })?;
    let id_token = token.id_token.ok_or_else(|| {
        log::warn!("OAuth2 token answer has no id_token: does `scope` contain `openid`?");
        Oauth2Error::ExchangeCodeError
    })?;
    let (username, verified_emails) = decode_id_token(&id_token)?;
    Ok(OAuthResponse {
        access_token: token.access_token,
        username,
        verified_emails,
    })
}

/// Reads the name and the verified address of an OpenID Connect ID token.
///
/// The signature is not checked: the token is received straight from the token endpoint over TLS,
/// which OpenID Connect Core (section 3.1.3.7) accepts as proof of its origin.
///
/// # Arguments
/// * `id_token` - the JWT of the token answer
///
/// # Returns
/// The display name (`name`, else `preferred_username`, else the local part of the address) and
/// the verified addresses. The list is empty when the provider does not state
/// `email_verified = true`, and such a sign-in is refused later.
pub fn decode_id_token(id_token: &str) -> Result<(String, Vec<String>), Oauth2Error> {
    let claims = id_token
        .split('.')
        .nth(1)
        .and_then(|part| BASE64_URL_SAFE_NO_PAD.decode(part).ok())
        .and_then(|raw| serde_json::from_slice::<serde_json::Value>(&raw).ok())
        .ok_or(Oauth2Error::DecodeIdTokenError)?;

    let email = claims["email"].as_str().filter(|email| !email.is_empty());
    // Some providers send the flag as a string rather than as a boolean
    let verified = matches!(&claims["email_verified"], serde_json::Value::Bool(true))
        || claims["email_verified"].as_str() == Some("true");
    let verified_emails = email
        .filter(|_| verified)
        .map(str::to_string)
        .into_iter()
        .collect();

    let username = ["name", "preferred_username"]
        .iter()
        .find_map(|claim| claims[*claim].as_str().filter(|value| !value.is_empty()))
        .or_else(|| email.and_then(|email| email.split('@').next()))
        .ok_or(Oauth2Error::DecodeIdTokenError)?
        .to_string();

    Ok((username, verified_emails))
}
