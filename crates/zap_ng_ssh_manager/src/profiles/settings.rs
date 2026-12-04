// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

//! The settings of an SSH profile, and how a profile inherits the ones it does not set.
//!
//! A profile, a group's defaults and the global defaults are all a [`ProfileSettings`]: every
//! setting optional, holding only what that layer overrides. A [`ResolvedSettings`] is the same
//! list with a value for every setting, made by laying the layers over the built-in defaults.

use serde::{Deserialize, Serialize};

/// How the session authenticates.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AuthMethod {
    /// Every method the server accepts, in turn.
    #[default]
    Auto,
    Password,
    PublicKey,
    Agent,
    KeyboardInteractive,
}

/// What happens to the tab when its session ends.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SessionEndBehavior {
    /// Close only when the session was ended on purpose (`exit` or ctrl-d).
    #[default]
    Auto,
    Keep,
    Reconnect,
    Close,
}

/// What the backspace key sends.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BackspaceMode {
    #[default]
    Backspace,
    CtrlH,
    CtrlQuestion,
    Delete,
}

impl BackspaceMode {
    /// The bytes sent in place of a lone DEL (0x7f) from the terminal.
    pub fn bytes(self) -> &'static [u8] {
        match self {
            BackspaceMode::Backspace | BackspaceMode::CtrlQuestion => b"\x7f",
            BackspaceMode::CtrlH => b"\x08",
            BackspaceMode::Delete => b"\x1b[3~",
        }
    }
}

/// Whether closing a tab with a live session asks first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WarnOnClose {
    /// As the global option says.
    #[default]
    Inherit,
    Yes,
    No,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ForwardType {
    #[default]
    Local,
    Remote,
    Dynamic,
}

/// One forwarded port.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForwardedPort {
    #[serde(rename = "type", default)]
    pub kind: ForwardType,
    #[serde(default)]
    pub host: String,
    #[serde(default)]
    pub port: u16,
    #[serde(default)]
    pub target_address: String,
    #[serde(default)]
    pub target_port: u16,
    #[serde(default)]
    pub description: String,
}

impl Default for ForwardedPort {
    /// What the form for a new forward starts with.
    fn default() -> Self {
        Self {
            kind: ForwardType::Local,
            host: "127.0.0.1".into(),
            port: 8000,
            target_address: "127.0.0.1".into(),
            target_port: 80,
            description: String::new(),
        }
    }
}

impl std::fmt::Display for ForwardedPort {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Self {
            kind,
            host,
            port,
            target_address,
            target_port,
            ..
        } = self;
        match kind {
            ForwardType::Local => write!(
                f,
                "(local) {host}:{port} \u{2192} (remote) {target_address}:{target_port}"
            ),
            ForwardType::Remote => write!(
                f,
                "(remote) {host}:{port} \u{2192} (local) {target_address}:{target_port}"
            ),
            ForwardType::Dynamic => write!(f, "(dynamic) {host}:{port}"),
        }
    }
}

/// One step of a login script: when the output shows `expect`, `send` is typed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoginScript {
    #[serde(default)]
    pub expect: String,
    #[serde(default)]
    pub send: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_regex: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub optional: bool,
}

/// Declares the settings once: the sparse layer, the resolved form and the built-in defaults.
macro_rules! profile_settings {
    ($( $(#[$meta:meta])* $field:ident : $ty:ty = $default:expr ),* $(,)?) => {
        /// One layer of settings: only what this layer overrides is set.
        #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
        pub struct ProfileSettings {
            $(
                $(#[$meta])*
                #[serde(default, skip_serializing_if = "Option::is_none")]
                pub $field: Option<$ty>,
            )*
        }

        /// Every setting with its value, after inheritance.
        #[derive(Clone, Debug, PartialEq)]
        pub struct ResolvedSettings {
            $( $(#[$meta])* pub $field: $ty, )*
        }

        impl Default for ResolvedSettings {
            /// The built-in defaults.
            fn default() -> Self {
                Self { $( $field: $default, )* }
            }
        }

        impl ProfileSettings {
            /// This layer laid over `base`: what it sets wins.
            pub fn over(&self, base: &ResolvedSettings) -> ResolvedSettings {
                ResolvedSettings {
                    $( $field: self.$field.clone().unwrap_or_else(|| base.$field.clone()), )*
                }
            }

            /// Drops every setting whose value is what the layer would inherit anyway, so that
            /// a later change to the defaults reaches it.
            pub fn strip_inherited(&mut self, inherited: &ResolvedSettings) {
                $(
                    if self.$field.as_ref() == Some(&inherited.$field) {
                        self.$field = None;
                    }
                )*
            }

            /// A layer that sets everything, as an editor's working copy.
            pub fn from_resolved(resolved: &ResolvedSettings) -> Self {
                Self { $( $field: Some(resolved.$field.clone()), )* }
            }

            /// Whether the layer overrides nothing.
            pub fn is_empty(&self) -> bool {
                true $( && self.$field.is_none() )*
            }
        }
    };
}

profile_settings! {
    /// A CSS colour (`#rrggbb`) for the icon and the tab; empty for none.
    color: String = String::new(),
    /// Keep the profile's name as the tab title whatever the remote shell reports.
    disable_dynamic_title: bool = true,
    behavior_on_session_end: SessionEndBehavior = SessionEndBehavior::Auto,
    /// Clear the connection log from the terminal once connected.
    clear_service_messages_on_connect: bool = true,
    /// The name of a colour scheme for this profile's tabs; empty for the app's.
    terminal_color_scheme: String = String::new(),

    host: String = String::new(),
    port: u16 = 22,
    /// Empty: ask on every connection. A leading `$` names an environment variable.
    user: String = "root".to_string(),
    auth: AuthMethod = AuthMethod::Auto,
    /// Paths of private keys. `%h` and `%r` stand for the host and the user.
    private_keys: Vec<String> = Vec::new(),
    /// Milliseconds between keepalive messages; 0 sends none.
    keepalive_interval: u32 = 5000,
    keepalive_count_max: u32 = 10,
    /// Milliseconds to wait for the connection; 0 for ssh's own limit.
    ready_timeout: u32 = 0,
    x11: bool = false,
    skip_banner: bool = false,
    /// The id of the SSH profile to connect through; empty for none.
    jump_host: String = String::new(),
    agent_forward: bool = false,
    warn_on_close: WarnOnClose = WarnOnClose::Inherit,
    /// Enabled algorithms of each kind. An empty list leaves the choice to ssh.
    kex: Vec<String> = Vec::new(),
    host_key: Vec<String> = Vec::new(),
    cipher: Vec<String> = Vec::new(),
    hmac: Vec<String> = Vec::new(),
    compression: Vec<String> = Vec::new(),
    /// A command whose stdin and stdout stand in for the network connection; empty for none.
    proxy_command: String = String::new(),
    forwarded_ports: Vec<ForwardedPort> = Vec::new(),
    scripts: Vec<LoginScript> = Vec::new(),
    socks_proxy_host: String = String::new(),
    /// 0 for the default, 1080.
    socks_proxy_port: u16 = 0,
    http_proxy_host: String = String::new(),
    /// 0 for the default, 8080.
    http_proxy_port: u16 = 0,
    /// Open further tabs of the profile over the connection already there.
    reuse_session: bool = true,
    backspace: BackspaceMode = BackspaceMode::Backspace,
    /// The directory to change to after login; empty for none.
    cwd: String = String::new(),
    /// Duplicated and restored tabs start in the directory the tab was last in.
    remember_cwd: bool = false,
    term: String = "xterm-256color".to_string(),

    /// The zmx session to attach to after login; empty for none.
    zmx_session: String = String::new(),
    notes: String = String::new(),
    /// The id of a shared credential that supplies the user and the secret; empty for none.
    credential: String = String::new(),
}

/// How the connection reaches the host. It is not stored: it follows from which of the
/// settings are filled, in this order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectionMode {
    Direct,
    ProxyCommand,
    JumpHost,
    SocksProxy,
    HttpProxy,
}

impl ResolvedSettings {
    pub fn connection_mode(&self) -> ConnectionMode {
        if !self.proxy_command.is_empty() {
            ConnectionMode::ProxyCommand
        } else if !self.jump_host.is_empty() {
            ConnectionMode::JumpHost
        } else if !self.socks_proxy_host.is_empty() {
            ConnectionMode::SocksProxy
        } else if !self.http_proxy_host.is_empty() {
            ConnectionMode::HttpProxy
        } else {
            ConnectionMode::Direct
        }
    }

    /// The SOCKS proxy's port, with its default.
    pub fn socks_port(&self) -> u16 {
        if self.socks_proxy_port == 0 {
            1080
        } else {
            self.socks_proxy_port
        }
    }

    /// The HTTP proxy's port, with its default.
    pub fn http_port(&self) -> u16 {
        if self.http_proxy_port == 0 {
            8080
        } else {
            self.http_proxy_port
        }
    }

    /// The terminal type to request, never blank.
    pub fn term_or_default(&self) -> &str {
        let term = self.term.trim();
        if term.is_empty() {
            "xterm-256color"
        } else {
            term
        }
    }
}

impl ProfileSettings {
    /// Empties the settings of every connection mode but `mode`, as saving a profile does, so
    /// that the mode read back is the one chosen.
    pub fn keep_only_mode(&mut self, mode: ConnectionMode) {
        if mode != ConnectionMode::ProxyCommand {
            self.proxy_command = Some(String::new());
        }
        if mode != ConnectionMode::JumpHost {
            self.jump_host = Some(String::new());
        }
        if mode != ConnectionMode::SocksProxy {
            self.socks_proxy_host = Some(String::new());
            self.socks_proxy_port = Some(0);
        }
        if mode != ConnectionMode::HttpProxy {
            self.http_proxy_host = Some(String::new());
            self.http_proxy_port = Some(0);
        }
    }
}

#[cfg(test)]
#[path = "settings_tests.rs"]
mod tests;
