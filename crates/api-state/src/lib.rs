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
mod audit;
mod bearer;
mod database;
mod password;
mod profile;
pub mod signed_in;
mod state;

pub use utils::{SessionId, UserId};

pub use bearer::{AuthenticatedAdmin, AuthenticatedUser};
pub use database::{DeleteGroupError, UserChangeError};
pub use password::UserPasswordInfo;
pub use profile::ProfileError;
pub use state::ApiState;

pub mod types;
