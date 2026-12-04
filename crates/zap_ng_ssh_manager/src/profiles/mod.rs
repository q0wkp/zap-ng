// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

//! SSH profiles: the hosts the user connects to, in groups, each inheriting what it does not
//! set from its group's defaults and the global ones. The model, and the behaviour of the
//! selector and the lists built on it, follow the profile manager of Tabby
//! (https://github.com/Eugeny/tabby).

pub mod document;
pub mod migrate;
pub mod openssh;
pub mod quick_connect;
pub mod selector;
pub mod settings;
pub mod state;
pub mod store;

pub use document::{
    BUILT_IN_GROUP_ID, CredentialKind, GroupNode, ManagerOptions, Profile, ProfileGroup,
    ProfilesDocument, ResolvedProfile, SharedCredential, TEMPLATE_PROFILE_ID, UNGROUPED_ID,
    template_profile,
};
pub use migrate::{LegacyHosts, migrate_legacy_hosts};
pub use openssh::{
    IMPORTED_GROUP_NAME, default_private_keys, import_openssh_profiles, imported_profile_id,
};
pub use quick_connect::{parse_quick_connect, quick_connect_string};
pub use selector::{
    GROUP_PATH_SEPARATOR, SelectorAction, SelectorGroup, SelectorOption, filter_options,
    move_selection, selector_options,
};
pub use settings::{
    AuthMethod, BackspaceMode, ConnectionMode, ForwardType, ForwardedPort, LoginScript,
    ProfileSettings, ResolvedSettings, SessionEndBehavior, WarnOnClose,
};
pub use state::ManagerState;
pub use store::{
    PROFILES_FILE_NAME, STATE_FILE_NAME, StoreError, load_profiles, load_state, save_profiles,
    save_state,
};
