// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Where the app keeps the add-on components it downloads (see the crate `zap_ng_components`).

use std::path::PathBuf;

use zap_ng_components::Store;

/// The add-on components on this computer. Restoring the factory settings removes them with the
/// rest of the data directory.
pub fn store() -> Store {
    Store::new(store_directory())
}

pub(crate) fn store_directory() -> PathBuf {
    warp_core::paths::data_dir().join("components")
}
