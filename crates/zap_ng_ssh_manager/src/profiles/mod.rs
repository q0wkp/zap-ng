// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! SSH profiles: the hosts the user connects to, in groups, each inheriting what it does not
//! set from its group's defaults and the global ones. The model, and the behaviour of the
//! selector and the lists built on it, follow the profile manager of Tabby
//! (https://github.com/Eugeny/tabby).

pub mod algorithms;
pub mod app_forwards;
pub mod askpass;
pub mod command;
pub mod dialogs;
mod directory_names;
pub mod document;
pub mod known_hosts;
pub mod list;
pub mod login_script;
pub mod memory;
pub mod openssh;
pub mod passphrases;
pub mod prompts;
pub mod proxy;
pub mod questions;
pub mod quick_connect;
pub mod saved_secrets;
pub mod selector;
pub mod session;
pub mod session_end;
pub mod settings;
pub mod state;
pub mod store;
pub mod sync;
pub mod tree;
pub mod typed;

pub use algorithms::{LocalAlgorithms, local_algorithms, parse_algorithm_list};
pub use app_forwards::{
    APP_FORWARDS_FILE_NAME, AfterExit, AppForward, AppForwardsFile, ForwardHost, ForwardLine,
    ForwardStatus, ForwardingSsh, after_exit, classify_forward_line, load_app_forwards,
    parse_forward_spec, parse_forwarding_ssh, reconnect_delay, save_app_forwards, short_port,
};
pub use command::{
    CommandError, CommandOptions, ControlOperation, LoginUser, SshCommand, after_login_line,
    asks_for_user, change_directory_line, control_args, control_command_args, control_path,
    forward_args, forward_command, login_user, own_control_path, reattach_after_login_line,
    remote_command, sftp_command, ssh_command, zmx_reattach_line,
};
pub use dialogs::{
    ChangedHostKeyChoice, PromptAnswer, PromptChoice, PromptInput, REMEMBER_BY_DEFAULT,
    asks_about_accepted_key, echoes_answer, links_in, offers_remember, prompt_answer, prompt_input,
    saved_secret_was_rejected,
};
pub use document::{
    BUILT_IN_GROUP_ID, CredentialKind, GroupNode, ManagerOptions, Profile, ProfileGroup,
    ProfilesDocument, ResolvedProfile, SharedCredential, TEMPLATE_PROFILE_ID, UNGROUPED_ID,
    template_profile,
};
pub use known_hosts::{
    KnownKey, OneTimeHostKey, forget_changed_host_key, forget_host_args, key_fingerprint,
    key_type_name, known_hosts_files, known_key_on_line, last_known_key, user_known_hosts_files,
    without_added_key, without_key_on_line,
};
pub use list::{
    BaseChoice, GroupRow, ListOptions, ListRow, ProfileOrigin, ProfileRow, base_profile_choices,
    list_rows,
};
pub use login_script::{LoginScripts, unescape};
pub use memory::{
    MEMORY_CONTEXT_LIMIT, MEMORY_NOTE_LIMIT, MemoryError, MemoryOwner, NestedTarget, append_note,
    context_excerpt, ensure_memory_file, holds_private_key, launched_memory_owner,
    nested_memory_owner, read_memory, typed_memory_owner,
};
pub use openssh::{
    IMPORTED_GROUP_NAME, default_private_keys, import_openssh_profiles, imported_profile_id,
};
pub use passphrases::{import_passphrase, old_passphrase_slots, old_passphrase_slots_of};
pub use prompts::{
    ChangedHostKey, LoginOutput, PasswordAnswer, PasswordPrompts, SshPrompt, asks_for_password,
    authentication_was_rejected, is_connection_remark, login_output, parse_changed_host_key,
    parse_prompt, typed_password_question,
};
pub use questions::{
    Launch, Outcome, Question, Questions, SecretSlot, TypedPassword, key_passphrase_slot,
    passphrase_slot, password_slot, typed_password_slot,
};
pub use quick_connect::{parse_quick_connect, quick_connect_string};
pub use saved_secrets::{
    SavedSecret, SavedSecretKind, root_password, root_password_slot, saved_secrets,
};
pub use selector::{
    GROUP_PATH_SEPARATOR, SelectorAction, SelectorGroup, SelectorOption, color_rgb, filter_options,
    group_profiles, move_selection, selector_options,
};
pub use session::{
    ForwardField, ForwardFields, Forwards, Session, SessionEffect, SessionEnd, SessionSetup,
    SessionState,
};
pub use session_end::{
    InputTail, SSH_ERROR_STATUS, SessionEndAction, connection_was_lost, on_session_end, on_ssh_exit,
};
pub use settings::{
    AuthMethod, BackspaceMode, ConnectionMode, ForwardType, ForwardedPort, LoginScript,
    ProfileSettings, ResolvedSettings, SessionEndBehavior, WarnOnClose,
};
pub use state::ManagerState;
pub use store::{
    MANAGER_FILE_NAME, MEMORY_FILE_NAME, OPENSSH_DIRECTORY_NAME, PROFILE_FILE_NAME,
    PROFILES_DIRECTORY_NAME, ProfileStore, SSH_DIRECTORY_NAME, STATE_FILE_NAME, StoreError,
    UnreadableProfile, load_profiles, load_state, openssh_directory_name, save_profiles,
    save_state,
};
pub use tree::{
    TreeGroupRow, TreeProfileRow, TreeRow, TreeRowId, move_targets, move_tree_selection,
    parent_row, tree_is_empty, tree_rows,
};
pub use typed::{
    ResolvedDestination, TypedKind, TypedSsh, TypedSshTimeouts, UnwrappedArgs,
    configured_control_path, master_args, parse_typed_ssh, resolve_destination,
    without_warpify_wrapper,
};
