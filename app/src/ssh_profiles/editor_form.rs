// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

//! The working copy behind the profile editor: the values the dialog shows, the texts of its
//! fields, what each field inherits, validation, and what saving writes. It knows nothing of
//! views, so that all of it can be tested alone.
//!
//! The form starts from the resolved values (what the profile sets, over what it inherits).
//! Saving keeps only what differs from what the profile would inherit, as Tabby does, so that
//! a later change to a default reaches every profile that did not override it.

use uuid::Uuid;
use zap_ng_ssh_manager::profiles::{
    AuthMethod, BackspaceMode, ConnectionMode, ForwardType, ForwardedPort, LoginScript, Profile,
    ProfileGroup, ProfileSettings, ProfilesDocument, ResolvedSettings, SessionEndBehavior,
    WarnOnClose,
};

/// What the form edits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormKind {
    Profile,
    /// A group: its name, parent, icon and colour, and the defaults of its profiles.
    Group,
    /// The defaults of every profile.
    GlobalDefaults,
}

/// A field edited as text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TextField {
    Name,
    /// The colour of the profile (or, in a defaults form, of the profiles that inherit it).
    Color,
    /// A group's own colour.
    GroupColor,
    Host,
    Port,
    ProxyCommand,
    SocksProxyHost,
    SocksProxyPort,
    HttpProxyHost,
    HttpProxyPort,
    User,
    ZmxSession,
    Notes,
    Cwd,
    Term,
    KeepaliveInterval,
    KeepaliveCountMax,
    ReadyTimeout,
    ForwardHost,
    ForwardPort,
    ForwardTargetAddress,
    ForwardTargetPort,
    ForwardDescription,
}

impl TextField {
    pub const ALL: &'static [TextField] = &[
        TextField::Name,
        TextField::Color,
        TextField::GroupColor,
        TextField::Host,
        TextField::Port,
        TextField::ProxyCommand,
        TextField::SocksProxyHost,
        TextField::SocksProxyPort,
        TextField::HttpProxyHost,
        TextField::HttpProxyPort,
        TextField::User,
        TextField::ZmxSession,
        TextField::Notes,
        TextField::Cwd,
        TextField::Term,
        TextField::KeepaliveInterval,
        TextField::KeepaliveCountMax,
        TextField::ReadyTimeout,
        TextField::ForwardHost,
        TextField::ForwardPort,
        TextField::ForwardTargetAddress,
        TextField::ForwardTargetPort,
        TextField::ForwardDescription,
    ];

    /// The setting the field edits, when it edits one.
    pub fn setting(self) -> Option<SettingKey> {
        Some(match self {
            TextField::Color => SettingKey::Color,
            TextField::Host => SettingKey::Host,
            TextField::Port => SettingKey::Port,
            TextField::ProxyCommand => SettingKey::ProxyCommand,
            TextField::SocksProxyHost => SettingKey::SocksProxyHost,
            TextField::SocksProxyPort => SettingKey::SocksProxyPort,
            TextField::HttpProxyHost => SettingKey::HttpProxyHost,
            TextField::HttpProxyPort => SettingKey::HttpProxyPort,
            TextField::User => SettingKey::User,
            TextField::ZmxSession => SettingKey::ZmxSession,
            TextField::Notes => SettingKey::Notes,
            TextField::Cwd => SettingKey::Cwd,
            TextField::Term => SettingKey::Term,
            TextField::KeepaliveInterval => SettingKey::KeepaliveInterval,
            TextField::KeepaliveCountMax => SettingKey::KeepaliveCountMax,
            TextField::ReadyTimeout => SettingKey::ReadyTimeout,
            TextField::Name
            | TextField::GroupColor
            | TextField::ForwardHost
            | TextField::ForwardPort
            | TextField::ForwardTargetAddress
            | TextField::ForwardTargetPort
            | TextField::ForwardDescription => return None,
        })
    }
}

/// A setting that is on or off.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BoolField {
    DisableDynamicTitle,
    ClearServiceMessagesOnConnect,
    X11,
    AgentForward,
    SkipBanner,
    ReuseSession,
    RememberCwd,
}

impl BoolField {
    pub const ALL: &'static [BoolField] = &[
        BoolField::DisableDynamicTitle,
        BoolField::ClearServiceMessagesOnConnect,
        BoolField::X11,
        BoolField::AgentForward,
        BoolField::SkipBanner,
        BoolField::ReuseSession,
        BoolField::RememberCwd,
    ];

    pub fn setting(self) -> SettingKey {
        match self {
            BoolField::DisableDynamicTitle => SettingKey::DisableDynamicTitle,
            BoolField::ClearServiceMessagesOnConnect => SettingKey::ClearServiceMessagesOnConnect,
            BoolField::X11 => SettingKey::X11,
            BoolField::AgentForward => SettingKey::AgentForward,
            BoolField::SkipBanner => SettingKey::SkipBanner,
            BoolField::ReuseSession => SettingKey::ReuseSession,
            BoolField::RememberCwd => SettingKey::RememberCwd,
        }
    }
}

/// One of the lists of algorithms.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AlgorithmKind {
    Cipher,
    Kex,
    Hmac,
    HostKey,
    Compression,
}

impl AlgorithmKind {
    /// In the order the tab lists them.
    pub const ALL: [AlgorithmKind; 5] = [
        AlgorithmKind::Cipher,
        AlgorithmKind::Kex,
        AlgorithmKind::Hmac,
        AlgorithmKind::HostKey,
        AlgorithmKind::Compression,
    ];

    pub fn setting(self) -> SettingKey {
        match self {
            AlgorithmKind::Cipher => SettingKey::Cipher,
            AlgorithmKind::Kex => SettingKey::Kex,
            AlgorithmKind::Hmac => SettingKey::Hmac,
            AlgorithmKind::HostKey => SettingKey::HostKey,
            AlgorithmKind::Compression => SettingKey::Compression,
        }
    }
}

/// Names every setting once, with the operations the form needs on any of them.
macro_rules! setting_keys {
    ($( $key:ident => $field:ident ),* $(,)?) => {
        /// One setting of a profile.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum SettingKey {
            $( $key, )*
        }

        impl SettingKey {
            pub const ALL: &'static [SettingKey] = &[ $( SettingKey::$key, )* ];

            /// Whether `layer` sets this setting.
            fn is_set(self, layer: &ProfileSettings) -> bool {
                match self {
                    $( SettingKey::$key => layer.$field.is_some(), )*
                }
            }

            /// Gives this setting in `to` the value it has in `from`.
            fn copy(self, from: &ResolvedSettings, to: &mut ResolvedSettings) {
                match self {
                    $( SettingKey::$key => to.$field = from.$field.clone(), )*
                }
            }
        }
    };
}

setting_keys! {
    Color => color,
    DisableDynamicTitle => disable_dynamic_title,
    BehaviorOnSessionEnd => behavior_on_session_end,
    ClearServiceMessagesOnConnect => clear_service_messages_on_connect,
    TerminalColorScheme => terminal_color_scheme,
    Host => host,
    Port => port,
    User => user,
    Auth => auth,
    PrivateKeys => private_keys,
    KeepaliveInterval => keepalive_interval,
    KeepaliveCountMax => keepalive_count_max,
    ReadyTimeout => ready_timeout,
    X11 => x11,
    SkipBanner => skip_banner,
    JumpHost => jump_host,
    AgentForward => agent_forward,
    WarnOnClose => warn_on_close,
    Kex => kex,
    HostKey => host_key,
    Cipher => cipher,
    Hmac => hmac,
    Compression => compression,
    ProxyCommand => proxy_command,
    ForwardedPorts => forwarded_ports,
    Scripts => scripts,
    SocksProxyHost => socks_proxy_host,
    SocksProxyPort => socks_proxy_port,
    HttpProxyHost => http_proxy_host,
    HttpProxyPort => http_proxy_port,
    ReuseSession => reuse_session,
    Backspace => backspace,
    Cwd => cwd,
    RememberCwd => remember_cwd,
    Term => term,
    ZmxSession => zmx_session,
    Notes => notes,
    Credential => credential,
}

/// The settings that say how the connection reaches the host. They are reset together.
pub const CONNECTION_SETTINGS: &[SettingKey] = &[
    SettingKey::ProxyCommand,
    SettingKey::JumpHost,
    SettingKey::SocksProxyHost,
    SettingKey::SocksProxyPort,
    SettingKey::HttpProxyHost,
    SettingKey::HttpProxyPort,
];

/// Why the form cannot be saved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormError {
    /// A group has no name.
    NameMissing,
    /// A profile has no host to connect to.
    HostMissing,
    /// The field holds something that is not a number in the field's range.
    InvalidNumber(TextField),
    /// The field holds something that is not a colour.
    InvalidColor(TextField),
}

impl FormError {
    /// The field the error is shown next to.
    pub fn field(self) -> TextField {
        match self {
            FormError::NameMissing => TextField::Name,
            FormError::HostMissing => TextField::Host,
            FormError::InvalidNumber(field) | FormError::InvalidColor(field) => field,
        }
    }
}

/// The form for a forwarded port not yet added, as its fields hold it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForwardDraft {
    pub kind: ForwardType,
    pub host: String,
    pub port: String,
    pub target_address: String,
    pub target_port: String,
    pub description: String,
}

impl From<&ForwardedPort> for ForwardDraft {
    fn from(forward: &ForwardedPort) -> Self {
        Self {
            kind: forward.kind,
            host: forward.host.clone(),
            port: forward.port.to_string(),
            target_address: forward.target_address.clone(),
            target_port: forward.target_port.to_string(),
            description: forward.description.clone(),
        }
    }
}

impl Default for ForwardDraft {
    fn default() -> Self {
        Self::from(&ForwardedPort::default())
    }
}

/// A colour as the profiles file stores it, `#rrggbb` in lower case; empty for none. `None`
/// when `text` is not a colour. Three hex digits stand for six, and the `#` may be left out.
pub fn normalize_color(text: &str) -> Option<String> {
    let text = text.trim();
    if text.is_empty() {
        return Some(String::new());
    }
    let digits = text.strip_prefix('#').unwrap_or(text);
    if !digits.chars().all(|ch| ch.is_ascii_hexdigit()) {
        return None;
    }
    let digits = digits.to_ascii_lowercase();
    match digits.len() {
        6 => Some(format!("#{digits}")),
        3 => Some(
            std::iter::once('#')
                .chain(digits.chars().flat_map(|ch| [ch, ch]))
                .collect(),
        ),
        _ => None,
    }
}

/// The red, green and blue of a stored colour.
pub fn color_components(color: &str) -> Option<(u8, u8, u8)> {
    let color = normalize_color(color)?;
    let digits = color.strip_prefix('#')?;
    let component = |at: usize| u8::from_str_radix(digits.get(at..at + 2)?, 16).ok();
    Some((component(0)?, component(2)?, component(4)?))
}

/// The number a field holds; `empty` when it holds nothing.
fn parse_number<N: std::str::FromStr>(text: &str, empty: N) -> Option<N> {
    let text = text.trim();
    if text.is_empty() {
        Some(empty)
    } else {
        text.parse().ok()
    }
}

/// A number as its field shows it: nothing for zero where zero means "the default".
fn number_text(value: u32, blank_when_zero: bool) -> String {
    if value == 0 && blank_when_zero {
        String::new()
    } else {
        value.to_string()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct EditorForm {
    kind: FormKind,
    /// The id of the profile or the group; empty for the global defaults. A new profile or
    /// group has its id from the start, so that its secrets can be saved under it at once.
    id: String,
    /// Whether saving creates the profile or the group.
    is_new: bool,
    name: String,
    /// The profile's group, or the group's parent; empty for none.
    group: String,
    icon: String,
    group_color: String,
    /// A group named in the dialog, created on save if the profile is still in it.
    pending_group: Option<ProfileGroup>,
    mode: ConnectionMode,
    /// The values as the dialog shows them. The numbers edited as text are in `numbers`
    /// while being typed, and here once they read as numbers.
    values: ResolvedSettings,
    /// What the profile inherits where it sets nothing.
    inherited: ResolvedSettings,
    port: String,
    socks_proxy_port: String,
    http_proxy_port: String,
    keepalive_interval: String,
    keepalive_count_max: String,
    ready_timeout: String,
    forward: ForwardDraft,
}

impl EditorForm {
    fn new(
        kind: FormKind,
        id: String,
        is_new: bool,
        values: ResolvedSettings,
        inherited: ResolvedSettings,
    ) -> Self {
        let mut form = Self {
            kind,
            id,
            is_new,
            name: String::new(),
            group: String::new(),
            icon: String::new(),
            group_color: String::new(),
            pending_group: None,
            mode: values.connection_mode(),
            values,
            inherited,
            port: String::new(),
            socks_proxy_port: String::new(),
            http_proxy_port: String::new(),
            keepalive_interval: String::new(),
            keepalive_count_max: String::new(),
            ready_timeout: String::new(),
            forward: ForwardDraft::default(),
        };
        form.refresh_number_texts();
        form
    }

    /// The form on `profile`. A profile the document does not hold is new; a built-in one is
    /// opened as a copy, since built-in profiles are not stored.
    pub fn for_profile(document: &ProfilesDocument, profile: &Profile) -> Self {
        let profile = if profile.is_builtin {
            document.new_profile_from(profile)
        } else {
            profile.clone()
        };
        let is_new = document.profile(&profile.id).is_none();
        let id = if profile.id.is_empty() {
            Uuid::new_v4().to_string()
        } else {
            profile.id.clone()
        };
        let group = document
            .group(&profile.group)
            .map(|group| group.id.clone())
            .unwrap_or_default();
        let inherited = document.inherited(&group, false, false);
        let values = profile.settings.over(&inherited);
        let mut form = Self::new(FormKind::Profile, id, is_new, values, inherited);
        form.name = profile.name;
        form.group = group;
        form.icon = profile.icon;
        form
    }

    /// The form on `group`: its own fields, and the defaults of its profiles.
    pub fn for_group(document: &ProfilesDocument, group: &ProfileGroup) -> Self {
        let is_new = document.group(&group.id).is_none();
        let id = if group.id.is_empty() || group.id == "new" {
            Uuid::new_v4().to_string()
        } else {
            group.id.clone()
        };
        // A group's defaults lie over the global ones.
        let inherited = document.inherited("", false, true);
        let values = group.defaults.over(&inherited);
        let mut form = Self::new(FormKind::Group, id, is_new, values, inherited);
        form.name = group.name.clone();
        form.group = document
            .valid_parents(&form.id)
            .iter()
            .find(|parent| parent.id == group.parent)
            .map(|parent| parent.id.clone())
            .unwrap_or_default();
        form.icon = group.icon.clone();
        form.group_color = group.color.clone();
        form
    }

    /// The form on the defaults of every profile.
    pub fn for_global_defaults(document: &ProfilesDocument) -> Self {
        // The global defaults lie over the built-in ones.
        let inherited = document.inherited("", true, true);
        let values = document.defaults.over(&inherited);
        Self::new(
            FormKind::GlobalDefaults,
            String::new(),
            false,
            values,
            inherited,
        )
    }

    pub fn kind(&self) -> FormKind {
        self.kind
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn is_new(&self) -> bool {
        self.is_new
    }

    /// Whether the form edits defaults alone, without a host of its own.
    pub fn is_defaults(&self) -> bool {
        self.kind != FormKind::Profile
    }

    pub fn group(&self) -> &str {
        &self.group
    }

    pub fn icon(&self) -> &str {
        &self.icon
    }

    pub fn set_icon(&mut self, icon: &str) {
        self.icon = icon.to_string();
    }

    pub fn pending_group(&self) -> Option<&ProfileGroup> {
        self.pending_group.as_ref()
    }

    pub fn mode(&self) -> ConnectionMode {
        self.mode
    }

    /// Chooses how the connection reaches the host. What the other modes' fields hold stays
    /// until the form is saved, so that switching back loses nothing.
    pub fn set_mode(&mut self, mode: ConnectionMode) {
        self.mode = mode;
    }

    /// The values as the dialog shows them.
    pub fn values(&self) -> &ResolvedSettings {
        &self.values
    }

    /// What a field left alone would hold.
    pub fn inherited(&self) -> &ResolvedSettings {
        &self.inherited
    }

    pub fn forward(&self) -> &ForwardDraft {
        &self.forward
    }

    pub fn set_forward_kind(&mut self, kind: ForwardType) {
        self.forward.kind = kind;
    }

    fn refresh_number_texts(&mut self) {
        self.port = self.values.port.to_string();
        self.socks_proxy_port = number_text(self.values.socks_proxy_port.into(), true);
        self.http_proxy_port = number_text(self.values.http_proxy_port.into(), true);
        self.keepalive_interval = self.values.keepalive_interval.to_string();
        self.keepalive_count_max = self.values.keepalive_count_max.to_string();
        self.ready_timeout = number_text(self.values.ready_timeout, true);
    }

    /// What the field shows.
    pub fn text(&self, field: TextField) -> &str {
        match field {
            TextField::Name => &self.name,
            TextField::Color => &self.values.color,
            TextField::GroupColor => &self.group_color,
            TextField::Host => &self.values.host,
            TextField::Port => &self.port,
            TextField::ProxyCommand => &self.values.proxy_command,
            TextField::SocksProxyHost => &self.values.socks_proxy_host,
            TextField::SocksProxyPort => &self.socks_proxy_port,
            TextField::HttpProxyHost => &self.values.http_proxy_host,
            TextField::HttpProxyPort => &self.http_proxy_port,
            TextField::User => &self.values.user,
            TextField::ZmxSession => &self.values.zmx_session,
            TextField::Notes => &self.values.notes,
            TextField::Cwd => &self.values.cwd,
            TextField::Term => &self.values.term,
            TextField::KeepaliveInterval => &self.keepalive_interval,
            TextField::KeepaliveCountMax => &self.keepalive_count_max,
            TextField::ReadyTimeout => &self.ready_timeout,
            TextField::ForwardHost => &self.forward.host,
            TextField::ForwardPort => &self.forward.port,
            TextField::ForwardTargetAddress => &self.forward.target_address,
            TextField::ForwardTargetPort => &self.forward.target_port,
            TextField::ForwardDescription => &self.forward.description,
        }
    }

    /// Takes what was typed into the field. A number that does not read as one is kept as
    /// typed and reported by [`Self::errors`]; the value keeps what it last was.
    pub fn set_text(&mut self, field: TextField, text: &str) {
        let text = text.to_string();
        match field {
            TextField::Name => self.name = text,
            TextField::Color => self.values.color = text,
            TextField::GroupColor => self.group_color = text,
            TextField::Host => self.values.host = text,
            TextField::Port => {
                if let Some(port) = parse_number(&text, 22) {
                    self.values.port = port;
                }
                self.port = text;
            }
            TextField::ProxyCommand => self.values.proxy_command = text,
            TextField::SocksProxyHost => self.values.socks_proxy_host = text,
            TextField::SocksProxyPort => {
                if let Some(port) = parse_number(&text, 0) {
                    self.values.socks_proxy_port = port;
                }
                self.socks_proxy_port = text;
            }
            TextField::HttpProxyHost => self.values.http_proxy_host = text,
            TextField::HttpProxyPort => {
                if let Some(port) = parse_number(&text, 0) {
                    self.values.http_proxy_port = port;
                }
                self.http_proxy_port = text;
            }
            TextField::User => self.values.user = text,
            TextField::ZmxSession => self.values.zmx_session = text,
            TextField::Notes => self.values.notes = text,
            TextField::Cwd => self.values.cwd = text,
            TextField::Term => self.values.term = text,
            TextField::KeepaliveInterval => {
                if let Some(interval) = parse_number(&text, 0) {
                    self.values.keepalive_interval = interval;
                }
                self.keepalive_interval = text;
            }
            TextField::KeepaliveCountMax => {
                let default = ResolvedSettings::default().keepalive_count_max;
                if let Some(count) = parse_number(&text, default) {
                    self.values.keepalive_count_max = count;
                }
                self.keepalive_count_max = text;
            }
            TextField::ReadyTimeout => {
                if let Some(timeout) = parse_number(&text, 0) {
                    self.values.ready_timeout = timeout;
                }
                self.ready_timeout = text;
            }
            TextField::ForwardHost => self.forward.host = text,
            TextField::ForwardPort => self.forward.port = text,
            TextField::ForwardTargetAddress => self.forward.target_address = text,
            TextField::ForwardTargetPort => self.forward.target_port = text,
            TextField::ForwardDescription => self.forward.description = text,
        }
    }

    pub fn flag(&self, field: BoolField) -> bool {
        match field {
            BoolField::DisableDynamicTitle => self.values.disable_dynamic_title,
            BoolField::ClearServiceMessagesOnConnect => {
                self.values.clear_service_messages_on_connect
            }
            BoolField::X11 => self.values.x11,
            BoolField::AgentForward => self.values.agent_forward,
            BoolField::SkipBanner => self.values.skip_banner,
            BoolField::ReuseSession => self.values.reuse_session,
            BoolField::RememberCwd => self.values.remember_cwd,
        }
    }

    pub fn toggle(&mut self, field: BoolField) {
        let flag = match field {
            BoolField::DisableDynamicTitle => &mut self.values.disable_dynamic_title,
            BoolField::ClearServiceMessagesOnConnect => {
                &mut self.values.clear_service_messages_on_connect
            }
            BoolField::X11 => &mut self.values.x11,
            BoolField::AgentForward => &mut self.values.agent_forward,
            BoolField::SkipBanner => &mut self.values.skip_banner,
            BoolField::ReuseSession => &mut self.values.reuse_session,
            BoolField::RememberCwd => &mut self.values.remember_cwd,
        };
        *flag = !*flag;
    }

    pub fn set_auth(&mut self, auth: AuthMethod) {
        self.values.auth = auth;
    }

    pub fn set_session_end(&mut self, behavior: SessionEndBehavior) {
        self.values.behavior_on_session_end = behavior;
    }

    pub fn set_backspace(&mut self, mode: BackspaceMode) {
        self.values.backspace = mode;
    }

    pub fn set_warn_on_close(&mut self, warn: WarnOnClose) {
        self.values.warn_on_close = warn;
    }

    /// Chooses the profile to connect through; an empty id for none.
    pub fn set_jump_host(&mut self, id: &str) {
        self.values.jump_host = id.to_string();
    }

    /// Chooses the shared credential; an empty id for none.
    pub fn set_credential(&mut self, id: &str) {
        self.values.credential = id.to_string();
    }

    /// Chooses the colour scheme; an empty name for the app's.
    pub fn set_color_scheme(&mut self, name: &str) {
        self.values.terminal_color_scheme = name.to_string();
    }

    pub fn set_color(&mut self, color: &str) {
        self.values.color = color.to_string();
    }

    pub fn set_group_color(&mut self, color: &str) {
        self.group_color = color.to_string();
    }

    /// Adds a private key; one already listed is not added again.
    pub fn add_private_key(&mut self, path: &str) {
        let path = path.trim();
        if !path.is_empty() && !self.values.private_keys.iter().any(|key| key == path) {
            self.values.private_keys.push(path.to_string());
        }
    }

    pub fn remove_private_key(&mut self, index: usize) {
        if index < self.values.private_keys.len() {
            self.values.private_keys.remove(index);
        }
    }

    /// What is wrong with the forward being typed, by field.
    pub fn forward_errors(&self) -> Vec<FormError> {
        let mut errors = Vec::new();
        if self.forward.port.trim().parse::<u16>().is_err() {
            errors.push(FormError::InvalidNumber(TextField::ForwardPort));
        }
        if self.forward.kind != ForwardType::Dynamic
            && self.forward.target_port.trim().parse::<u16>().is_err()
        {
            errors.push(FormError::InvalidNumber(TextField::ForwardTargetPort));
        }
        errors
    }

    /// Adds the forward being typed to the list and starts a new one. Nothing happens while
    /// one of its ports is not a port.
    pub fn add_forward(&mut self) -> bool {
        if !self.forward_errors().is_empty() {
            return false;
        }
        let draft = &self.forward;
        let dynamic = draft.kind == ForwardType::Dynamic;
        self.values.forwarded_ports.push(ForwardedPort {
            kind: draft.kind,
            host: draft.host.trim().to_string(),
            port: draft.port.trim().parse().unwrap_or_default(),
            target_address: if dynamic {
                String::new()
            } else {
                draft.target_address.trim().to_string()
            },
            target_port: if dynamic {
                0
            } else {
                draft.target_port.trim().parse().unwrap_or_default()
            },
            description: draft.description.trim().to_string(),
        });
        self.forward = ForwardDraft::default();
        true
    }

    /// Takes the forward off the list and puts it back into the fields, as Tabby does, so
    /// that a forward is changed by removing it and adding it again.
    pub fn remove_forward(&mut self, index: usize) {
        if index < self.values.forwarded_ports.len() {
            let removed = self.values.forwarded_ports.remove(index);
            self.forward = ForwardDraft::from(&removed);
        }
    }

    pub fn scripts(&self) -> &[LoginScript] {
        &self.values.scripts
    }

    pub fn add_script(&mut self) {
        self.values.scripts.push(LoginScript::default());
    }

    pub fn remove_script(&mut self, index: usize) {
        if index < self.values.scripts.len() {
            self.values.scripts.remove(index);
        }
    }

    /// Moves a script one place up (`delta` -1) or down (+1); at the ends nothing moves.
    pub fn move_script(&mut self, index: usize, delta: isize) {
        let Some(target) = index.checked_add_signed(delta) else {
            return;
        };
        if index < self.values.scripts.len() && target < self.values.scripts.len() {
            self.values.scripts.swap(index, target);
        }
    }

    pub fn set_script_expect(&mut self, index: usize, text: &str) {
        if let Some(script) = self.values.scripts.get_mut(index) {
            script.expect = text.to_string();
        }
    }

    pub fn set_script_send(&mut self, index: usize, text: &str) {
        if let Some(script) = self.values.scripts.get_mut(index) {
            script.send = text.to_string();
        }
    }

    pub fn toggle_script_regex(&mut self, index: usize) {
        if let Some(script) = self.values.scripts.get_mut(index) {
            script.is_regex = !script.is_regex;
        }
    }

    pub fn toggle_script_optional(&mut self, index: usize) {
        if let Some(script) = self.values.scripts.get_mut(index) {
            script.optional = !script.optional;
        }
    }

    pub fn algorithms(&self, kind: AlgorithmKind) -> &[String] {
        match kind {
            AlgorithmKind::Cipher => &self.values.cipher,
            AlgorithmKind::Kex => &self.values.kex,
            AlgorithmKind::Hmac => &self.values.hmac,
            AlgorithmKind::HostKey => &self.values.host_key,
            AlgorithmKind::Compression => &self.values.compression,
        }
    }

    /// Ticks or unticks an algorithm. The lists are kept sorted, as Tabby keeps them, but for
    /// compression, whose order is the order of preference.
    pub fn toggle_algorithm(&mut self, kind: AlgorithmKind, name: &str) {
        let list = match kind {
            AlgorithmKind::Cipher => &mut self.values.cipher,
            AlgorithmKind::Kex => &mut self.values.kex,
            AlgorithmKind::Hmac => &mut self.values.hmac,
            AlgorithmKind::HostKey => &mut self.values.host_key,
            AlgorithmKind::Compression => &mut self.values.compression,
        };
        match list.iter().position(|enabled| enabled == name) {
            Some(index) => {
                list.remove(index);
            }
            None => {
                list.push(name.to_string());
                if kind != AlgorithmKind::Compression {
                    list.sort();
                }
            }
        }
    }

    /// What `group` gives the profiles in it, a group named in the dialog included.
    fn inherited_in(&self, document: &ProfilesDocument, group: &str) -> ResolvedSettings {
        // A group not yet created has no defaults of its own.
        document.inherited(group, false, false)
    }

    /// Moves the profile into `group` (empty for none), or gives a group that parent. A
    /// profile's fields that it did not override take what the new group gives, while what it
    /// overrides stays.
    pub fn set_group(&mut self, document: &ProfilesDocument, group: &str) {
        if self.kind == FormKind::Profile {
            let overrides = self.layer();
            self.inherited = self.inherited_in(document, group);
            // Numbers being typed that do not read as numbers stay as typed.
            let texts = self.number_texts();
            self.values = overrides.over(&self.inherited);
            self.refresh_number_texts();
            self.restore_invalid_number_texts(texts);
        }
        self.group = group.to_string();
    }

    /// Names a group that does not exist yet and moves the profile into it. The group is
    /// created when the form is saved with the profile still in it.
    pub fn set_new_group(&mut self, document: &ProfilesDocument, name: &str) {
        let name = name.trim();
        if name.is_empty() || self.kind != FormKind::Profile {
            return;
        }
        // Naming an existing group chooses it.
        if let Some(existing) = document
            .groups
            .iter()
            .find(|group| group.name == name && group.parent.is_empty())
        {
            let id = existing.id.clone();
            self.set_group(document, &id);
            return;
        }
        let group = ProfileGroup {
            id: Uuid::new_v4().to_string(),
            name: name.to_string(),
            ..Default::default()
        };
        let id = group.id.clone();
        self.pending_group = Some(group);
        self.set_group(document, &id);
    }

    fn number_texts(&self) -> [(TextField, String); 6] {
        [
            TextField::Port,
            TextField::SocksProxyPort,
            TextField::HttpProxyPort,
            TextField::KeepaliveInterval,
            TextField::KeepaliveCountMax,
            TextField::ReadyTimeout,
        ]
        .map(|field| (field, self.text(field).to_string()))
    }

    fn restore_invalid_number_texts(&mut self, texts: [(TextField, String); 6]) {
        for (field, text) in texts {
            if self.number_error(field, &text) {
                self.set_text(field, &text);
            }
        }
    }

    fn number_error(&self, field: TextField, text: &str) -> bool {
        match field {
            TextField::Port | TextField::SocksProxyPort | TextField::HttpProxyPort => {
                parse_number::<u16>(text, 0).is_none()
            }
            TextField::KeepaliveInterval
            | TextField::KeepaliveCountMax
            | TextField::ReadyTimeout => parse_number::<u32>(text, 0).is_none(),
            _ => false,
        }
    }

    /// The values with the colour as it is stored, where it reads as a colour.
    fn stored_values(&self) -> ResolvedSettings {
        let mut values = self.values.clone();
        if let Some(color) = normalize_color(&values.color) {
            values.color = color;
        }
        values
    }

    /// What the form sets over `inherited`: the values that differ from it, with the fields
    /// of the connection modes not chosen emptied.
    fn layer_over(&self, inherited: &ResolvedSettings) -> ProfileSettings {
        let mut layer = ProfileSettings::from_resolved(&self.stored_values());
        layer.keep_only_mode(self.mode);
        layer.strip_inherited(inherited);
        layer
    }

    /// What the form overrides of what it inherited when it was opened or last changed group.
    pub fn layer(&self) -> ProfileSettings {
        self.layer_over(&self.inherited)
    }

    /// Whether the setting holds something other than what it would inherit.
    pub fn overrides(&self, key: SettingKey) -> bool {
        key.is_set(&self.layer())
    }

    pub fn overrides_any(&self, keys: &[SettingKey]) -> bool {
        let layer = self.layer();
        keys.iter().any(|key| key.is_set(&layer))
    }

    /// Gives the settings back what they inherit.
    pub fn reset(&mut self, keys: &[SettingKey]) {
        for key in keys {
            key.copy(&self.inherited, &mut self.values);
        }
        self.refresh_number_texts_of(keys);
        if keys.iter().any(|key| CONNECTION_SETTINGS.contains(key)) {
            self.mode = self.values.connection_mode();
        }
    }

    /// Gives every setting back what it inherits.
    pub fn reset_all(&mut self) {
        self.reset(SettingKey::ALL);
    }

    fn refresh_number_texts_of(&mut self, keys: &[SettingKey]) {
        for key in keys {
            match key {
                SettingKey::Port => self.port = self.values.port.to_string(),
                SettingKey::SocksProxyPort => {
                    self.socks_proxy_port = number_text(self.values.socks_proxy_port.into(), true)
                }
                SettingKey::HttpProxyPort => {
                    self.http_proxy_port = number_text(self.values.http_proxy_port.into(), true)
                }
                SettingKey::KeepaliveInterval => {
                    self.keepalive_interval = self.values.keepalive_interval.to_string()
                }
                SettingKey::KeepaliveCountMax => {
                    self.keepalive_count_max = self.values.keepalive_count_max.to_string()
                }
                SettingKey::ReadyTimeout => {
                    self.ready_timeout = number_text(self.values.ready_timeout, true)
                }
                _ => {}
            }
        }
    }

    /// The name the profile is saved under: the one typed, or, as Tabby does for a profile
    /// saved without one, `user@host:port`.
    pub fn name_to_save(&self) -> String {
        let name = self.name.trim();
        if name.is_empty() && self.kind == FormKind::Profile {
            format!(
                "{}@{}:{}",
                self.values.user,
                self.values.host.trim(),
                self.values.port
            )
        } else {
            name.to_string()
        }
    }

    /// Everything that keeps the form from being saved.
    pub fn errors(&self) -> Vec<FormError> {
        let mut errors = Vec::new();
        match self.kind {
            FormKind::Group => {
                if self.name.trim().is_empty() {
                    errors.push(FormError::NameMissing);
                }
                if normalize_color(&self.group_color).is_none() {
                    errors.push(FormError::InvalidColor(TextField::GroupColor));
                }
            }
            FormKind::Profile => {
                // With a proxy command the command is the connection, and the host may stay
                // empty.
                if self.mode != ConnectionMode::ProxyCommand && self.values.host.trim().is_empty() {
                    errors.push(FormError::HostMissing);
                }
            }
            FormKind::GlobalDefaults => {}
        }
        if normalize_color(&self.values.color).is_none() {
            errors.push(FormError::InvalidColor(TextField::Color));
        }
        for (field, text) in self.number_texts() {
            if self.number_error(field, &text) {
                errors.push(FormError::InvalidNumber(field));
            }
        }
        errors
    }

    /// The error shown next to `field`, if it has one.
    pub fn error_for(&self, field: TextField) -> Option<FormError> {
        self.errors()
            .into_iter()
            .find(|error| error.field() == field)
    }

    /// Writes the form into `document`: the profile (after the group named in the dialog, if
    /// the profile is in it), the group, or the global defaults, each holding only what
    /// differs from what it inherits there. Returns the id of what was written, empty for the
    /// global defaults.
    pub fn save(&self, document: &mut ProfilesDocument) -> Result<String, Vec<FormError>> {
        let errors = self.errors();
        if !errors.is_empty() {
            return Err(errors);
        }
        match self.kind {
            FormKind::Profile => {
                if let Some(pending) = &self.pending_group {
                    if pending.id == self.group {
                        document.write_group(pending.clone());
                    }
                }
                let group = document
                    .group(&self.group)
                    .map(|group| group.id.clone())
                    .unwrap_or_default();
                let settings = self.layer_over(&document.inherited(&group, false, false));
                Ok(document.write_profile(Profile {
                    id: self.id.clone(),
                    name: self.name_to_save(),
                    group,
                    icon: self.icon.clone(),
                    settings,
                    ..Default::default()
                }))
            }
            FormKind::Group => {
                let defaults = self.layer_over(&document.inherited("", false, true));
                Ok(document.write_group(ProfileGroup {
                    id: self.id.clone(),
                    name: self.name.trim().to_string(),
                    parent: self.group.clone(),
                    icon: self.icon.clone(),
                    color: normalize_color(&self.group_color).unwrap_or_default(),
                    defaults,
                }))
            }
            FormKind::GlobalDefaults => {
                document.defaults = self.layer_over(&document.inherited("", true, true));
                Ok(String::new())
            }
        }
    }
}

#[cfg(test)]
#[path = "editor_form_tests.rs"]
mod tests;
