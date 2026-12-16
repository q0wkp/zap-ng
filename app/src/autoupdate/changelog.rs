// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by q0wkp in 2026: returned no changelog, as only Warp's removed Stable, Preview, Dev and Local channels had one.

use std::sync::Arc;

use anyhow::Result;
use channel_versions::Changelog;

/// Returns the changelog of the running version. Neither ZapNG nor the integration tests publish
/// a changelog for their versions, so there is none.
pub async fn get_current_changelog(_client: Arc<http_client::Client>) -> Result<Option<Changelog>> {
    Ok(None)
}
