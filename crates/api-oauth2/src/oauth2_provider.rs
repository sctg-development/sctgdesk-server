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
use std::{future::Future, pin::Pin};

use crate::{
    errors::Oauth2Error,
    oauth_provider::{exchange_oidc_code, OAuthProvider, OAuthProviderFactory, OAuthResponse},
    Provider, ProviderConfig,
};

use url::form_urlencoded;

pub struct Oauth2Provider {
    provider_config: ProviderConfig,
}

impl OAuthProviderFactory for Oauth2Provider {
    fn new() -> Self {
        let provider_config = Self::get_provider_config(Provider::Oauth2);
        Self { provider_config }
    }
}
impl OAuthProvider for Oauth2Provider {
    fn get_redirect_url(&self, callback_url: &str, state: &str) -> String {
        let redirect_url =
            form_urlencoded::byte_serialize(callback_url.as_bytes()).collect::<String>();
        let scope = form_urlencoded::byte_serialize(self.provider_config.scope.as_bytes())
            .collect::<String>();
        let state = form_urlencoded::byte_serialize(state.as_bytes()).collect::<String>();

        format!(
            "{}?client_id={}&redirect_uri={}&response_type=code&scope={}&state={}",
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

        // Standard providers accept the secret in the header or in the body; both are sent
        Box::pin(
            async move { exchange_oidc_code(&provider_config, &code, &callback_url, true).await },
        )
    }

    fn get_provider_type(&self) -> crate::Provider {
        Provider::Oauth2
    }
}
