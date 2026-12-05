// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

//! The dialog that edits an SSH profile, a profile group or the defaults of every profile,
//! laid out as Tabby's edit-profile modal: name, group, icon, colour and the options of any
//! tab on the left, the SSH settings under a row of tabs on the right.
//!
//! The values and what saving writes are [`EditorForm`]'s; this view binds its fields to the
//! form and holds what only a dialog has: which tab is shown, the questions it asks, and the
//! secrets it puts into the keychain.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use warpui::elements::{ClippedScrollStateHandle, MouseStateHandle};
use warpui::keymap::FixedBinding;
use warpui::platform::FilePickerConfiguration;
use warpui::ui_components::switch::SwitchStateHandle;
use warpui::{
    AppContext, Entity, FocusContext, SingletonEntity, TypedActionView, View, ViewContext,
    ViewHandle,
};
use zap_ng_ssh_manager::profiles::{
    local_algorithms, passphrase_slot, password_slot, AuthMethod, BackspaceMode, ConnectionMode,
    CredentialKind, ForwardType, LocalAlgorithms, ResolvedProfile, SecretSlot, SessionEndBehavior,
    SharedCredential, WarnOnClose,
};
use zap_ng_ssh_manager::{KeychainSecretStore, SecretKind, SshSecretStore};

use super::editor_form::{AlgorithmKind, BoolField, EditorForm, FormKind, SettingKey, TextField};
use super::{SshEditTarget, SshProfiles};
use crate::appearance::Appearance;
use crate::editor::{
    EditorOptions, EditorView, EnterAction, EnterSettings, Event as EditorEvent,
    SingleLineEditorOptions, TextColors, TextOptions,
};
use crate::user_config::WarpConfig;
use crate::view_components::dropdown::{Dropdown, DropdownItem};

#[path = "editor_render.rs"]
mod render;

/// Binds Escape to the dialog: it closes the question on top, or asks to close the dialog.
pub fn init(app: &mut AppContext) {
    use warpui::keymap::macros::*;
    app.register_fixed_bindings(vec![FixedBinding::new(
        "escape",
        SshProfileEditorAction::Escape,
        id!("SshProfileEditor"),
    )]);
}

/// The tabs of the SSH settings, in Tabby's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorTab {
    General,
    Ports,
    Advanced,
    Ciphers,
    Colors,
    LoginScripts,
    Input,
}

impl EditorTab {
    pub const ALL: [EditorTab; 7] = [
        EditorTab::General,
        EditorTab::Ports,
        EditorTab::Advanced,
        EditorTab::Ciphers,
        EditorTab::Colors,
        EditorTab::LoginScripts,
        EditorTab::Input,
    ];

    fn label(self) -> String {
        match self {
            EditorTab::General => crate::t!("ssh-profiles-editor-tab-general"),
            EditorTab::Ports => crate::t!("ssh-profiles-editor-tab-ports"),
            EditorTab::Advanced => crate::t!("ssh-profiles-editor-tab-advanced"),
            EditorTab::Ciphers => crate::t!("ssh-profiles-editor-tab-ciphers"),
            EditorTab::Colors => crate::t!("ssh-profiles-editor-tab-colors"),
            EditorTab::LoginScripts => crate::t!("ssh-profiles-editor-tab-login-scripts"),
            EditorTab::Input => crate::t!("ssh-profiles-editor-tab-input"),
        }
    }
}

/// What a text typed into the small prompt is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PromptKind {
    /// The password saved for the profile.
    Password,
    /// The password of root on the profile's host.
    RootPassword,
    /// The secret of the shared credential selected in the manager.
    CredentialSecret,
    /// The name of a group to create and move the profile into.
    NewGroup,
}

impl PromptKind {
    fn is_secret(self) -> bool {
        self != PromptKind::NewGroup
    }
}

struct Prompt {
    kind: PromptKind,
    title: String,
}

/// What accepting a confirmation does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ConfirmThen {
    /// Close the dialog and lose what was changed.
    Discard,
    RemoveScript(usize),
    /// Give every setting back what it inherits.
    RestoreDefaults,
    /// Save the empty secret typed into the prompt.
    SaveEmptySecret,
    /// Delete the shared credential selected in the manager.
    DeleteCredential,
}

struct Confirm {
    title: String,
    detail: Option<String>,
    accept: String,
    cancel: String,
    /// Whether accepting destroys something, which colours the button.
    dangerous: bool,
    then: ConfirmThen,
}

/// The shared credentials while the manager is open: a working copy, written when it is
/// closed with Done.
struct CredentialManager {
    items: Vec<SharedCredential>,
    selected: Option<usize>,
    /// The ids of the credentials added here, whose secrets go when the manager is cancelled.
    added: Vec<String>,
    /// The ids of the credentials deleted here, whose secrets go when the manager is done.
    deleted: Vec<String>,
    /// Whether the selected credential has a saved secret.
    has_secret: bool,
}

/// A colour scheme the Colors tab offers.
struct Scheme {
    name: String,
    /// The background and a few of its terminal colours, as a preview.
    colors: Vec<warpui::color::ColorU>,
}

struct ScriptRow {
    expect: ViewHandle<EditorView>,
    send: ViewHandle<EditorView>,
}

/// The text fields of the shared credential manager.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CredentialField {
    Label,
    Username,
    KeyPath,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SshProfileEditorAction {
    Save,
    Cancel,
    Escape,
    SelectTab(EditorTab),
    SetMode(ConnectionMode),
    SetAuth(AuthMethod),
    Toggle(BoolField),
    /// Gives the settings back what they inherit.
    Reset(Vec<SettingKey>),
    /// Asks before giving every setting back what it inherits.
    RestoreDefaults,
    SetGroup(String),
    NewGroup,
    SetSessionEnd(SessionEndBehavior),
    SetBackspace(BackspaceMode),
    SetWarnOnClose(WarnOnClose),
    SetJumpHost(String),
    SetCredential(String),
    ManageCredentials,
    SetColor(String),
    SetGroupColor(String),
    ToggleIconBrowser,
    SetIcon(String),
    SetPassword,
    ForgetPassword,
    SetRootPassword,
    ForgetRootPassword,
    AddPrivateKey,
    PrivateKeyPicked(String),
    RemovePrivateKey(usize),
    ForgetPassphrase(usize),
    SetForwardKind(ForwardType),
    AddForward,
    RemoveForward(usize),
    ToggleAlgorithm(AlgorithmKind, String),
    SetColorScheme(String),
    AddScript,
    RemoveScript(usize),
    MoveScript(usize, isize),
    ToggleScriptRegex(usize),
    ToggleScriptOptional(usize),
    PromptSubmit,
    PromptCancel,
    ConfirmAccept,
    ConfirmCancel,
    CredentialAdd,
    CredentialSelect(usize),
    CredentialSetKind(CredentialKind),
    CredentialPickKey,
    CredentialKeyPicked(String),
    CredentialSetSecret,
    CredentialForgetSecret,
    CredentialDelete,
    CredentialsDone,
    CredentialsCancel,
}

pub enum SshProfileEditorEvent {
    /// The dialog is done, saved or not.
    Close,
}

pub struct SshProfileEditor {
    /// The working copy; `None` while the dialog is closed.
    form: Option<EditorForm>,
    /// The form as it was opened, to tell whether anything changed.
    opened: Option<EditorForm>,
    /// Where secrets are kept: the keychain.
    store: Arc<dyn SshSecretStore>,
    tab: EditorTab,
    /// Whether Save was pressed with something wrong, after which every error is shown. Until
    /// then a field the user has not reached is not marked.
    show_errors: bool,
    editors: HashMap<TextField, ViewHandle<EditorView>>,
    script_rows: Vec<ScriptRow>,
    group_dropdown: ViewHandle<Dropdown<SshProfileEditorAction>>,
    session_end_dropdown: ViewHandle<Dropdown<SshProfileEditorAction>>,
    jump_host_dropdown: ViewHandle<Dropdown<SshProfileEditorAction>>,
    credential_dropdown: ViewHandle<Dropdown<SshProfileEditorAction>>,
    backspace_dropdown: ViewHandle<Dropdown<SshProfileEditorAction>>,
    has_password: bool,
    has_root_password: bool,
    /// For each private key of the form, whether its passphrase is saved.
    key_passphrases: Vec<bool>,
    prompt: Option<Prompt>,
    prompt_editor: ViewHandle<EditorView>,
    secret_editor: ViewHandle<EditorView>,
    confirm: Option<Confirm>,
    credentials: Option<CredentialManager>,
    credential_editors: [ViewHandle<EditorView>; 3],
    /// What the local ssh supports; `None` until it has been asked.
    algorithms: Option<LocalAlgorithms>,
    schemes: Vec<Scheme>,
    scheme_search: ViewHandle<EditorView>,
    show_icons: bool,
    icon_search: ViewHandle<EditorView>,
    /// The states of the dialog's buttons and rows, by a name that is stable between
    /// renders. They are kept here so that a hover outlives the frame it began in.
    mouse_states: RefCell<HashMap<String, MouseStateHandle>>,
    switch_states: RefCell<HashMap<BoolField, SwitchStateHandle>>,
    left_scroll: ClippedScrollStateHandle,
    right_scroll: ClippedScrollStateHandle,
    credentials_scroll: ClippedScrollStateHandle,
}

/// Wider than either column of the dialog, so a list's box fills its column.
const DROPDOWN_MAX_WIDTH: f32 = 2000.;

fn text_options(appearance: &Appearance) -> TextOptions {
    let theme = appearance.theme();
    TextOptions {
        font_size_override: Some(appearance.ui_font_size()),
        font_family_override: Some(appearance.ui_font_family()),
        text_colors_override: Some(TextColors {
            default_color: theme.active_ui_text_color(),
            disabled_color: theme.disabled_ui_text_color(),
            hint_color: theme.disabled_ui_text_color(),
        }),
        ..Default::default()
    }
}

fn single_line_editor(
    placeholder: String,
    is_password: bool,
    ctx: &mut ViewContext<SshProfileEditor>,
) -> ViewHandle<EditorView> {
    ctx.add_typed_action_view(move |ctx| {
        let options = SingleLineEditorOptions {
            is_password,
            clear_selections_on_blur: true,
            text: text_options(Appearance::as_ref(ctx)),
            ..Default::default()
        };
        let mut editor = EditorView::single_line(options, ctx);
        // An empty field with no placeholder is laid out without a line of text and
        // collapses to its padding; a blank placeholder keeps the line.
        let placeholder = if placeholder.is_empty() {
            " ".to_string()
        } else {
            placeholder
        };
        editor.set_placeholder_text(placeholder, ctx);
        editor
    })
}

/// An editor of several lines, in which Enter starts a new line.
fn multi_line_editor(ctx: &mut ViewContext<SshProfileEditor>) -> ViewHandle<EditorView> {
    ctx.add_typed_action_view(|ctx| {
        let options = EditorOptions {
            text: text_options(Appearance::as_ref(ctx)),
            soft_wrap: true,
            autogrow: true,
            supports_vim_mode: false,
            clear_selections_on_blur: true,
            enter_settings: EnterSettings {
                enter: EnterAction::InsertNewLineIfMultiLine,
                shift_enter: EnterAction::InsertNewLineIfMultiLine,
                alt_enter: EnterAction::InsertNewLineIfMultiLine,
                ..Default::default()
            },
            ..Default::default()
        };
        EditorView::new(options, ctx)
    })
}

fn placeholder(field: TextField) -> String {
    match field {
        TextField::Color | TextField::GroupColor => "#000000".to_string(),
        TextField::Port => "22".to_string(),
        TextField::SocksProxyPort => "1080".to_string(),
        TextField::HttpProxyPort => "8080".to_string(),
        TextField::User => crate::t!("ssh-profiles-editor-user-placeholder"),
        TextField::Term => "xterm-256color".to_string(),
        TextField::KeepaliveInterval | TextField::ReadyTimeout => "0".to_string(),
        TextField::KeepaliveCountMax => "10".to_string(),
        _ => String::new(),
    }
}

/// A key's path as ssh names it when it asks for the passphrase: with the home directory in
/// place of a leading `~`.
fn expand_home(path: &str) -> String {
    match (path.strip_prefix("~/"), dirs::home_dir()) {
        (Some(rest), Some(home)) => home.join(rest).to_string_lossy().to_string(),
        _ => path.to_string(),
    }
}

fn set_text(editor: &ViewHandle<EditorView>, text: &str, ctx: &mut ViewContext<SshProfileEditor>) {
    if editor.as_ref(ctx).buffer_text(ctx) != text {
        editor.update(ctx, |editor, ctx| editor.set_buffer_text(text, ctx));
    }
}

impl SshProfileEditor {
    pub fn new(ctx: &mut ViewContext<Self>) -> Self {
        let mut editors = HashMap::new();
        for field in TextField::ALL {
            let field = *field;
            let editor = if field == TextField::Notes {
                multi_line_editor(ctx)
            } else {
                single_line_editor(placeholder(field), false, ctx)
            };
            ctx.subscribe_to_view(&editor, move |me, _, event, ctx| {
                me.handle_field_event(field, event, ctx);
            });
            editors.insert(field, editor);
        }

        let prompt_editor = single_line_editor(String::new(), false, ctx);
        let secret_editor = single_line_editor(String::new(), true, ctx);
        for editor in [&prompt_editor, &secret_editor] {
            ctx.subscribe_to_view(editor, |me, _, event, ctx| match event {
                EditorEvent::Enter => me.submit_prompt(ctx),
                EditorEvent::Escape => me.escape(ctx),
                _ => {}
            });
        }

        let credential_editors = [
            (
                CredentialField::Label,
                crate::t!("ssh-profiles-editor-credential-label"),
            ),
            (
                CredentialField::Username,
                crate::t!("ssh-profiles-editor-username"),
            ),
            (
                CredentialField::KeyPath,
                crate::t!("ssh-profiles-editor-credential-key-file"),
            ),
        ]
        .map(|(field, placeholder)| {
            let editor = single_line_editor(placeholder, false, ctx);
            ctx.subscribe_to_view(&editor, move |me, _, event, ctx| match event {
                EditorEvent::Edited(_) => me.credential_field_edited(field, ctx),
                EditorEvent::Escape => me.escape(ctx),
                _ => {}
            });
            editor
        });

        let scheme_search = single_line_editor(
            crate::t!("ssh-profiles-editor-search-color-schemes"),
            false,
            ctx,
        );
        let icon_search =
            single_line_editor(crate::t!("ssh-profiles-editor-search-icons"), false, ctx);
        for editor in [&scheme_search, &icon_search] {
            ctx.subscribe_to_view(editor, |me, _, event, ctx| match event {
                EditorEvent::Edited(_) => ctx.notify(),
                EditorEvent::Escape => me.escape(ctx),
                _ => {}
            });
        }

        let mut dropdown = || {
            ctx.add_typed_action_view(|ctx| {
                let mut dropdown = Dropdown::new(ctx);
                dropdown.set_main_axis_size(warpui::elements::MainAxisSize::Max, ctx);
                // As wide as the column it is in, like the text fields beside it.
                dropdown.set_top_bar_max_width(DROPDOWN_MAX_WIDTH);
                dropdown
            })
        };

        Self {
            form: None,
            opened: None,
            store: Arc::new(KeychainSecretStore),
            tab: EditorTab::General,
            show_errors: false,
            editors,
            script_rows: Vec::new(),
            group_dropdown: dropdown(),
            session_end_dropdown: dropdown(),
            jump_host_dropdown: dropdown(),
            credential_dropdown: dropdown(),
            backspace_dropdown: dropdown(),
            has_password: false,
            has_root_password: false,
            key_passphrases: Vec::new(),
            prompt: None,
            prompt_editor,
            secret_editor,
            confirm: None,
            credentials: None,
            credential_editors,
            algorithms: None,
            schemes: Vec::new(),
            scheme_search,
            show_icons: false,
            icon_search,
            mouse_states: RefCell::default(),
            switch_states: RefCell::default(),
            left_scroll: ClippedScrollStateHandle::default(),
            right_scroll: ClippedScrollStateHandle::default(),
            credentials_scroll: ClippedScrollStateHandle::default(),
        }
    }

    /// Whether the dialog is open.
    pub fn is_open(&self) -> bool {
        self.form.is_some()
    }

    /// Opens the dialog on `target`, starting from the values it has now.
    pub fn open(&mut self, target: &SshEditTarget, ctx: &mut ViewContext<Self>) {
        let form = {
            let document = SshProfiles::as_ref(ctx).document();
            match target {
                SshEditTarget::Profile(profile) => EditorForm::for_profile(document, profile),
                SshEditTarget::Group(group) => EditorForm::for_group(document, group),
                SshEditTarget::GlobalDefaults => EditorForm::for_global_defaults(document),
            }
        };
        let first_field = match form.kind() {
            FormKind::GlobalDefaults => TextField::Host,
            FormKind::Profile | FormKind::Group => TextField::Name,
        };
        self.opened = Some(form.clone());
        self.form = Some(form);
        self.tab = EditorTab::General;
        self.show_errors = false;
        self.prompt = None;
        self.confirm = None;
        self.credentials = None;
        self.show_icons = false;
        for editor in [&self.scheme_search, &self.icon_search] {
            set_text(editor, "", ctx);
        }
        self.sync_editors(ctx);
        self.sync_script_rows(ctx);
        self.refresh_dropdowns(ctx);
        self.refresh_secret_states();
        self.load_schemes(ctx);
        self.load_algorithms(ctx);
        ctx.focus(&self.editors[&first_field]);
        ctx.notify();
    }

    fn mouse(&self, key: impl Into<String>) -> MouseStateHandle {
        self.mouse_states
            .borrow_mut()
            .entry(key.into())
            .or_default()
            .clone()
    }

    fn switch(&self, field: BoolField) -> SwitchStateHandle {
        self.switch_states
            .borrow_mut()
            .entry(field)
            .or_default()
            .clone()
    }

    /// Whether anything differs from when the dialog was opened.
    pub fn is_dirty(&self) -> bool {
        self.form != self.opened
    }

    /// Puts the form's texts into the fields that show something else.
    fn sync_editors(&mut self, ctx: &mut ViewContext<Self>) {
        let Some(form) = &self.form else {
            return;
        };
        let texts: Vec<(TextField, String)> = TextField::ALL
            .iter()
            .map(|field| (*field, form.text(*field).to_string()))
            .collect();
        for (field, text) in texts {
            set_text(&self.editors[&field], &text, ctx);
        }
    }

    /// Makes a row of fields for every login script, each showing its script.
    fn sync_script_rows(&mut self, ctx: &mut ViewContext<Self>) {
        let scripts = match &self.form {
            Some(form) => form.scripts().to_vec(),
            None => Vec::new(),
        };
        self.script_rows.truncate(scripts.len());
        while self.script_rows.len() < scripts.len() {
            let index = self.script_rows.len();
            let expect = single_line_editor(String::new(), false, ctx);
            let send = single_line_editor(String::new(), false, ctx);
            ctx.subscribe_to_view(&expect, move |me, editor, event, ctx| match event {
                EditorEvent::Edited(_) => {
                    let text = editor.as_ref(ctx).buffer_text(ctx);
                    if let Some(form) = &mut me.form {
                        form.set_script_expect(index, &text);
                    }
                    ctx.notify();
                }
                EditorEvent::Escape => me.escape(ctx),
                _ => {}
            });
            ctx.subscribe_to_view(&send, move |me, editor, event, ctx| match event {
                EditorEvent::Edited(_) => {
                    let text = editor.as_ref(ctx).buffer_text(ctx);
                    if let Some(form) = &mut me.form {
                        form.set_script_send(index, &text);
                    }
                    ctx.notify();
                }
                EditorEvent::Escape => me.escape(ctx),
                _ => {}
            });
            self.script_rows.push(ScriptRow { expect, send });
        }
        for (row, script) in self.script_rows.iter().zip(&scripts) {
            set_text(&row.expect, &script.expect, ctx);
            set_text(&row.send, &script.send, ctx);
        }
    }

    fn refresh_dropdowns(&mut self, ctx: &mut ViewContext<Self>) {
        use SshProfileEditorAction as Action;
        let Some(form) = &self.form else {
            return;
        };
        let profiles = SshProfiles::as_ref(ctx);
        let document = profiles.document();

        // The group of a profile, or the parent of a group.
        let mut groups = vec![DropdownItem::new(
            crate::t!("ssh-profiles-editor-ungrouped"),
            Action::SetGroup(String::new()),
        )];
        let mut choices: Vec<(String, String)> = match form.kind() {
            FormKind::Group => document
                .valid_parents(form.id())
                .iter()
                .map(|group| (group.id.clone(), document.group_path(&group.id).join(" / ")))
                .collect(),
            _ => document
                .groups
                .iter()
                .map(|group| (group.id.clone(), document.group_path(&group.id).join(" / ")))
                .collect(),
        };
        if let Some(pending) = form.pending_group() {
            choices.push((pending.id.clone(), pending.name.clone()));
        }
        choices.sort_by_key(|(_, label)| label.to_lowercase());
        groups.extend(
            choices
                .into_iter()
                .map(|(id, label)| DropdownItem::new(label, Action::SetGroup(id))),
        );
        if form.kind() == FormKind::Profile {
            groups.push(DropdownItem::new(
                crate::t!("ssh-profiles-editor-new-group"),
                Action::NewGroup,
            ));
        }
        let group = Action::SetGroup(form.group().to_string());

        let session_end = [
            (
                SessionEndBehavior::Auto,
                crate::t!("ssh-profiles-editor-session-end-auto"),
            ),
            (
                SessionEndBehavior::Keep,
                crate::t!("ssh-profiles-editor-session-end-keep"),
            ),
            (
                SessionEndBehavior::Reconnect,
                crate::t!("ssh-profiles-editor-session-end-reconnect"),
            ),
            (
                SessionEndBehavior::Close,
                crate::t!("ssh-profiles-editor-session-end-close"),
            ),
        ]
        .map(|(behavior, label)| DropdownItem::new(label, Action::SetSessionEnd(behavior)))
        .to_vec();
        let session_end_selected = Action::SetSessionEnd(form.values().behavior_on_session_end);

        // The profiles to connect through: the stored ones but this one, and whatever the
        // setting names now even if it is not among them (a host of ~/.ssh/config).
        let jump_host = form.values().jump_host.clone();
        let mut jump_hosts = vec![DropdownItem::new(
            crate::t!("ssh-profiles-editor-jump-host-select"),
            Action::SetJumpHost(String::new()),
        )];
        let mut listed = jump_host.is_empty();
        for (id, label) in document.jump_host_choices() {
            if form.kind() == FormKind::Profile && id == form.id() {
                continue;
            }
            listed |= id == jump_host;
            jump_hosts.push(DropdownItem::new(label, Action::SetJumpHost(id)));
        }
        if !listed {
            let label = profiles
                .find(&jump_host)
                .map(|profile| profile.name.clone())
                .unwrap_or_else(|| jump_host.clone());
            jump_hosts.push(DropdownItem::new(
                label,
                Action::SetJumpHost(jump_host.clone()),
            ));
        }
        let jump_host_selected = Action::SetJumpHost(jump_host);

        let credential = form.values().credential.clone();
        let mut credentials = vec![DropdownItem::new(
            crate::t!("ssh-profiles-editor-credential-none"),
            Action::SetCredential(String::new()),
        )];
        for shared in &document.credentials {
            let label = if shared.label.is_empty() {
                shared.username.clone()
            } else {
                shared.label.clone()
            };
            credentials.push(DropdownItem::new(
                label,
                Action::SetCredential(shared.id.clone()),
            ));
        }
        credentials.push(DropdownItem::new(
            crate::t!("ssh-profiles-editor-credential-manage"),
            Action::ManageCredentials,
        ));
        let credential_selected = Action::SetCredential(
            document
                .credential(&credential)
                .map(|shared| shared.id.clone())
                .unwrap_or_default(),
        );

        let backspace = [
            (
                BackspaceMode::Backspace,
                crate::t!("ssh-profiles-editor-backspace-pass-through"),
            ),
            (
                BackspaceMode::CtrlH,
                crate::t!("ssh-profiles-editor-backspace-ctrl-h"),
            ),
            (
                BackspaceMode::CtrlQuestion,
                crate::t!("ssh-profiles-editor-backspace-ctrl-question"),
            ),
            (
                BackspaceMode::Delete,
                crate::t!("ssh-profiles-editor-backspace-delete"),
            ),
        ]
        .map(|(mode, label)| DropdownItem::new(label, Action::SetBackspace(mode)))
        .to_vec();
        let backspace_selected = Action::SetBackspace(form.values().backspace);

        for (dropdown, items, selected) in [
            (&self.group_dropdown, groups, group),
            (
                &self.session_end_dropdown,
                session_end,
                session_end_selected,
            ),
            (&self.jump_host_dropdown, jump_hosts, jump_host_selected),
            (&self.credential_dropdown, credentials, credential_selected),
            (&self.backspace_dropdown, backspace, backspace_selected),
        ] {
            dropdown.update(ctx, |dropdown, ctx| {
                dropdown.set_items(items, ctx);
                dropdown.set_selected_by_action(selected, ctx);
            });
        }
    }

    fn has_secret(&self, slot: &SecretSlot) -> bool {
        match self.store.get(&slot.0, slot.1) {
            Ok(secret) => secret.is_some(),
            Err(error) => {
                log::warn!("ssh profiles: could not read a saved secret: {error}");
                false
            }
        }
    }

    fn save_secret(&self, slot: &SecretSlot, secret: &str) -> bool {
        match self.store.set(&slot.0, slot.1, secret) {
            Ok(()) => true,
            Err(error) => {
                log::warn!("ssh profiles: could not save a secret: {error}");
                false
            }
        }
    }

    fn forget_secret(&self, slot: &SecretSlot) {
        if let Err(error) = self.store.delete(&slot.0, slot.1) {
            log::warn!("ssh profiles: could not delete a saved secret: {error}");
        }
    }

    /// Where the profile's own password is kept. Defaults have none.
    fn own_password_slot(&self, ctx: &AppContext) -> Option<SecretSlot> {
        let form = self.form.as_ref()?;
        if form.kind() != FormKind::Profile {
            return None;
        }
        let mut settings = form.values().clone();
        // The profile's own password, also while a shared credential supplies another.
        settings.credential = String::new();
        let resolved = ResolvedProfile {
            id: form.id().to_string(),
            name: form.text(TextField::Name).to_string(),
            group: form.group().to_string(),
            icon: form.icon().to_string(),
            is_builtin: false,
            openssh_alias: None,
            ssh_options: Vec::new(),
            settings,
        };
        Some(password_slot(
            SshProfiles::as_ref(ctx).document(),
            &resolved,
            &resolved.settings.user,
        ))
    }

    fn root_password_slot(&self) -> Option<SecretSlot> {
        let form = self.form.as_ref()?;
        (form.kind() == FormKind::Profile)
            .then(|| (form.id().to_string(), SecretKind::RootPassword))
    }

    /// Where the secret of a shared credential is kept: the password under the credential's
    /// id, the passphrase under its key.
    fn credential_slot(credential: &SharedCredential) -> SecretSlot {
        match credential.kind {
            CredentialKind::Password => (credential.id.clone(), SecretKind::OneKeyPassword),
            CredentialKind::Key => passphrase_slot(&expand_home(&credential.key_path)),
        }
    }

    /// Reads from the keychain which secrets are saved.
    fn refresh_secret_states(&mut self) {
        let Some(form) = &self.form else {
            return;
        };
        self.has_password = form.kind() == FormKind::Profile
            && self.has_secret(&(form.id().to_string(), SecretKind::Password));
        self.has_root_password = self
            .root_password_slot()
            .is_some_and(|slot| self.has_secret(&slot));
        self.key_passphrases = form
            .values()
            .private_keys
            .iter()
            .map(|key| self.has_secret(&passphrase_slot(&expand_home(key))))
            .collect();
        let selected_has_secret = self.credentials.as_ref().and_then(|manager| {
            let credential = manager.items.get(manager.selected?)?;
            Some(self.has_secret(&Self::credential_slot(credential)))
        });
        if let Some(manager) = &mut self.credentials {
            manager.has_secret = selected_has_secret.unwrap_or(false);
        }
    }

    /// Lists the app's colour schemes by name.
    fn load_schemes(&mut self, ctx: &mut ViewContext<Self>) {
        let mut schemes: Vec<Scheme> = WarpConfig::as_ref(ctx)
            .theme_config()
            .theme_items()
            .map(|(kind, theme)| {
                let colors = theme.terminal_colors().normal;
                Scheme {
                    name: kind.to_string(),
                    colors: vec![
                        theme.background().into_solid(),
                        colors.red.into(),
                        colors.green.into(),
                        colors.yellow.into(),
                        colors.blue.into(),
                        colors.magenta.into(),
                        colors.cyan.into(),
                    ],
                }
            })
            .collect();
        schemes.sort_by_key(|scheme| scheme.name.to_lowercase());
        schemes.dedup_by(|a, b| a.name == b.name);
        self.schemes = schemes;
    }

    /// Asks the local ssh which algorithms it supports, away from the main thread, the first
    /// time the dialog opens.
    fn load_algorithms(&mut self, ctx: &mut ViewContext<Self>) {
        if self.algorithms.is_some() {
            return;
        }
        ctx.spawn(
            async move { local_algorithms().clone() },
            |me, algorithms, ctx| {
                me.algorithms = Some(algorithms);
                ctx.notify();
            },
        );
    }

    fn handle_field_event(
        &mut self,
        field: TextField,
        event: &EditorEvent,
        ctx: &mut ViewContext<Self>,
    ) {
        match event {
            EditorEvent::Edited(_) => {
                let text = self.editors[&field].as_ref(ctx).buffer_text(ctx);
                if let Some(form) = &mut self.form {
                    if form.text(field) != text {
                        form.set_text(field, &text);
                    }
                }
                ctx.notify();
            }
            EditorEvent::Enter => {
                if matches!(
                    field,
                    TextField::ForwardHost
                        | TextField::ForwardPort
                        | TextField::ForwardTargetAddress
                        | TextField::ForwardTargetPort
                        | TextField::ForwardDescription
                ) {
                    self.add_forward(ctx);
                }
            }
            EditorEvent::Escape => self.escape(ctx),
            _ => {}
        }
    }

    fn add_forward(&mut self, ctx: &mut ViewContext<Self>) {
        if let Some(form) = &mut self.form {
            form.add_forward();
        }
        self.sync_editors(ctx);
        ctx.notify();
    }

    /// Escape closes what is on top: a question, the icons, or, after asking, the dialog.
    fn escape(&mut self, ctx: &mut ViewContext<Self>) {
        if self.confirm.is_some() {
            self.cancel_confirm(ctx);
        } else if self.prompt.is_some() {
            self.cancel_prompt(ctx);
        } else if self.credentials.is_some() {
            self.close_credentials(false, ctx);
        } else if self.show_icons {
            self.show_icons = false;
            ctx.notify();
        } else {
            self.cancel(ctx);
        }
    }

    /// Closes the dialog without saving, after asking when something was changed.
    pub fn cancel(&mut self, ctx: &mut ViewContext<Self>) {
        if self.form.is_none() {
            return;
        }
        if self.is_dirty() {
            self.confirm = Some(Confirm {
                title: crate::t!("ssh-profiles-editor-discard-title"),
                detail: Some(crate::t!("ssh-profiles-editor-discard-detail")),
                accept: crate::t!("ssh-profiles-editor-discard-accept"),
                cancel: crate::t!("ssh-profiles-editor-discard-cancel"),
                dangerous: true,
                then: ConfirmThen::Discard,
            });
            ctx.focus_self();
            ctx.notify();
        } else {
            self.discard(ctx);
        }
    }

    /// Closes the dialog and drops the working copy. The secrets saved for a profile that was
    /// never created go with it.
    fn discard(&mut self, ctx: &mut ViewContext<Self>) {
        if let Some(form) = &self.form {
            if form.kind() == FormKind::Profile && form.is_new() {
                for kind in [SecretKind::Password, SecretKind::RootPassword] {
                    self.forget_secret(&(form.id().to_string(), kind));
                }
            }
        }
        self.close(ctx);
    }

    fn close(&mut self, ctx: &mut ViewContext<Self>) {
        self.form = None;
        self.opened = None;
        self.prompt = None;
        self.confirm = None;
        self.credentials = None;
        for editor in [&self.secret_editor, &self.prompt_editor] {
            editor.update(ctx, |editor, ctx| {
                editor.clear_buffer_and_reset_undo_stack(ctx)
            });
        }
        ctx.emit(SshProfileEditorEvent::Close);
        ctx.notify();
    }

    /// Writes the form into the profiles and closes, or shows what is wrong.
    fn save(&mut self, ctx: &mut ViewContext<Self>) {
        let Some(form) = self.form.clone() else {
            return;
        };
        if let Some(error) = form.errors().first() {
            self.show_errors = true;
            // Show the tab the first mistake is on.
            self.tab = match error.field() {
                TextField::KeepaliveInterval
                | TextField::KeepaliveCountMax
                | TextField::ReadyTimeout => EditorTab::Advanced,
                TextField::Name | TextField::Color | TextField::GroupColor => self.tab,
                _ => EditorTab::General,
            };
            ctx.focus(&self.editors[&error.field()]);
            ctx.notify();
            return;
        }
        let saved = SshProfiles::handle(ctx).update(ctx, |profiles, ctx| {
            profiles.update(ctx, |document| form.save(document))
        });
        if saved.is_ok() {
            self.close(ctx);
        }
    }

    fn open_prompt(&mut self, kind: PromptKind, title: String, ctx: &mut ViewContext<Self>) {
        let editor = if kind.is_secret() {
            &self.secret_editor
        } else {
            &self.prompt_editor
        };
        editor.update(ctx, |editor, ctx| {
            editor.clear_buffer_and_reset_undo_stack(ctx)
        });
        ctx.focus(editor);
        self.prompt = Some(Prompt { kind, title });
        ctx.notify();
    }

    fn cancel_prompt(&mut self, ctx: &mut ViewContext<Self>) {
        let was_new_group = self
            .prompt
            .take()
            .is_some_and(|prompt| prompt.kind == PromptKind::NewGroup);
        self.secret_editor.update(ctx, |editor, ctx| {
            editor.clear_buffer_and_reset_undo_stack(ctx)
        });
        if was_new_group {
            // The list shows its "New group" entry as chosen: show the group again.
            self.refresh_dropdowns(ctx);
        }
        ctx.focus_self();
        ctx.notify();
    }

    fn submit_prompt(&mut self, ctx: &mut ViewContext<Self>) {
        let Some(prompt) = &self.prompt else {
            return;
        };
        if prompt.kind == PromptKind::NewGroup {
            let name = self.prompt_editor.as_ref(ctx).buffer_text(ctx);
            if name.trim().is_empty() {
                return;
            }
            self.prompt = None;
            let profiles = SshProfiles::handle(ctx);
            if let Some(form) = &mut self.form {
                form.set_new_group(profiles.as_ref(ctx).document(), &name);
            }
            self.sync_editors(ctx);
            self.refresh_dropdowns(ctx);
            ctx.focus_self();
            ctx.notify();
            return;
        }
        if self.secret_editor.as_ref(ctx).buffer_text(ctx).is_empty() {
            // As Tabby asks before it saves an empty password.
            self.confirm = Some(Confirm {
                title: crate::t!("ssh-profiles-editor-empty-password-title"),
                detail: Some(crate::t!("ssh-profiles-editor-empty-password-detail")),
                accept: crate::t!("common-save"),
                cancel: crate::t!("common-cancel"),
                dangerous: false,
                then: ConfirmThen::SaveEmptySecret,
            });
            ctx.focus_self();
            ctx.notify();
            return;
        }
        self.save_prompt_secret(ctx);
    }

    /// Puts the secret typed into the prompt where the prompt was opened for.
    fn save_prompt_secret(&mut self, ctx: &mut ViewContext<Self>) {
        let Some(prompt) = self.prompt.take() else {
            return;
        };
        let secret = self.secret_editor.as_ref(ctx).buffer_text(ctx);
        let slot = match prompt.kind {
            PromptKind::Password => self.own_password_slot(ctx),
            PromptKind::RootPassword => self.root_password_slot(),
            PromptKind::CredentialSecret => self.credentials.as_ref().and_then(|manager| {
                Some(Self::credential_slot(manager.items.get(manager.selected?)?))
            }),
            PromptKind::NewGroup => None,
        };
        if let Some(slot) = slot {
            self.save_secret(&slot, &secret);
        }
        self.secret_editor.update(ctx, |editor, ctx| {
            editor.clear_buffer_and_reset_undo_stack(ctx)
        });
        self.refresh_secret_states();
        ctx.focus_self();
        ctx.notify();
    }

    fn cancel_confirm(&mut self, ctx: &mut ViewContext<Self>) {
        let was_empty_secret = self
            .confirm
            .take()
            .is_some_and(|confirm| confirm.then == ConfirmThen::SaveEmptySecret);
        if was_empty_secret {
            // Back to the prompt, to type a password after all.
            ctx.focus(&self.secret_editor);
        } else {
            ctx.focus_self();
        }
        ctx.notify();
    }

    fn accept_confirm(&mut self, ctx: &mut ViewContext<Self>) {
        let Some(confirm) = self.confirm.take() else {
            return;
        };
        match confirm.then {
            ConfirmThen::Discard => self.discard(ctx),
            ConfirmThen::RemoveScript(index) => {
                if let Some(form) = &mut self.form {
                    form.remove_script(index);
                }
                self.sync_script_rows(ctx);
            }
            ConfirmThen::RestoreDefaults => {
                if let Some(form) = &mut self.form {
                    form.reset_all();
                }
                self.sync_editors(ctx);
                self.sync_script_rows(ctx);
                self.refresh_dropdowns(ctx);
                self.refresh_secret_states();
            }
            ConfirmThen::SaveEmptySecret => self.save_prompt_secret(ctx),
            ConfirmThen::DeleteCredential => self.delete_selected_credential(ctx),
        }
        ctx.notify();
    }

    fn open_credentials(&mut self, ctx: &mut ViewContext<Self>) {
        let items = SshProfiles::as_ref(ctx).document().credentials.clone();
        let chosen = self
            .form
            .as_ref()
            .map(|form| form.values().credential.clone())
            .unwrap_or_default();
        let selected = items
            .iter()
            .position(|credential| credential.id == chosen)
            .or((!items.is_empty()).then_some(0));
        self.credentials = Some(CredentialManager {
            items,
            selected,
            added: Vec::new(),
            deleted: Vec::new(),
            has_secret: false,
        });
        self.sync_credential_editors(ctx);
        self.refresh_secret_states();
        // The list shows its "Manage" entry as chosen: show the credential again.
        self.refresh_dropdowns(ctx);
        ctx.focus_self();
        ctx.notify();
    }

    fn selected_credential(&self) -> Option<&SharedCredential> {
        let manager = self.credentials.as_ref()?;
        manager.items.get(manager.selected?)
    }

    fn sync_credential_editors(&mut self, ctx: &mut ViewContext<Self>) {
        let texts = match self.selected_credential() {
            Some(credential) => [
                credential.label.clone(),
                credential.username.clone(),
                credential.key_path.clone(),
            ],
            None => Default::default(),
        };
        for (editor, text) in self.credential_editors.iter().zip(&texts) {
            set_text(editor, text, ctx);
        }
    }

    fn credential_editor(&self, field: CredentialField) -> &ViewHandle<EditorView> {
        match field {
            CredentialField::Label => &self.credential_editors[0],
            CredentialField::Username => &self.credential_editors[1],
            CredentialField::KeyPath => &self.credential_editors[2],
        }
    }

    fn credential_field_edited(&mut self, field: CredentialField, ctx: &mut ViewContext<Self>) {
        let text = self.credential_editor(field).as_ref(ctx).buffer_text(ctx);
        let Some(manager) = &mut self.credentials else {
            return;
        };
        let Some(credential) = manager
            .selected
            .and_then(|index| manager.items.get_mut(index))
        else {
            return;
        };
        match field {
            CredentialField::Label => credential.label = text,
            CredentialField::Username => credential.username = text,
            CredentialField::KeyPath => credential.key_path = text,
        }
        if field == CredentialField::KeyPath {
            // A passphrase is kept under its key's path.
            self.refresh_secret_states();
        }
        ctx.notify();
    }

    fn delete_selected_credential(&mut self, ctx: &mut ViewContext<Self>) {
        if let Some(manager) = &mut self.credentials {
            if let Some(index) = manager
                .selected
                .filter(|index| *index < manager.items.len())
            {
                let removed = manager.items.remove(index);
                manager.deleted.push(removed.id);
                manager.selected = if manager.items.is_empty() {
                    None
                } else {
                    Some(index.min(manager.items.len() - 1))
                };
            }
        }
        self.sync_credential_editors(ctx);
        self.refresh_secret_states();
    }

    /// Closes the manager: `done` writes the credentials, otherwise they stay as they were.
    fn close_credentials(&mut self, done: bool, ctx: &mut ViewContext<Self>) {
        let Some(manager) = self.credentials.take() else {
            return;
        };
        // The secrets of what no longer exists, or never came to exist, are removed.
        let gone = if done {
            &manager.deleted
        } else {
            &manager.added
        };
        for id in gone {
            for kind in [SecretKind::OneKeyPassword, SecretKind::Passphrase] {
                self.forget_secret(&(id.clone(), kind));
            }
        }
        if done {
            let items = manager.items;
            SshProfiles::handle(ctx).update(ctx, |profiles, ctx| {
                profiles.update(ctx, |document| document.credentials = items);
            });
            let profiles = SshProfiles::handle(ctx);
            if let Some(form) = &mut self.form {
                let chosen = form.values().credential.clone();
                if profiles
                    .as_ref(ctx)
                    .document()
                    .credential(&chosen)
                    .is_none()
                {
                    form.set_credential("");
                }
            }
        }
        self.refresh_dropdowns(ctx);
        ctx.focus_self();
        ctx.notify();
    }

    /// Keeps secrets in `store` and not in the keychain.
    #[cfg(any(test, feature = "integration_tests"))]
    pub(crate) fn set_store(&mut self, store: Arc<dyn SshSecretStore>) {
        self.store = store;
    }

    /// Opens or closes the list of groups, as a click on it does.
    #[cfg(feature = "integration_tests")]
    pub(crate) fn toggle_group_list(&mut self, ctx: &mut ViewContext<Self>) {
        self.group_dropdown
            .update(ctx, |dropdown, ctx| dropdown.toggle_expanded(ctx));
    }

    /// Scrolls both columns to `start` pixels from their top.
    #[cfg(feature = "integration_tests")]
    pub(crate) fn scroll_columns_to(&mut self, start: f32, ctx: &mut ViewContext<Self>) {
        let start = warpui::units::Pixels::new(start);
        self.left_scroll.scroll_to(start);
        self.right_scroll.scroll_to(start);
        ctx.notify();
    }

    #[cfg(test)]
    fn text(&self, field: TextField, app: &AppContext) -> String {
        self.editors[&field].as_ref(app).buffer_text(app)
    }
}

impl Entity for SshProfileEditor {
    type Event = SshProfileEditorEvent;
}

impl View for SshProfileEditor {
    fn ui_name() -> &'static str {
        "SshProfileEditor"
    }

    fn on_focus(&mut self, _focus_ctx: &FocusContext, _ctx: &mut ViewContext<Self>) {}

    fn render(&self, app: &AppContext) -> Box<dyn warpui::elements::Element> {
        self.render_editor(app)
    }
}

impl TypedActionView for SshProfileEditor {
    type Action = SshProfileEditorAction;

    fn handle_action(&mut self, action: &Self::Action, ctx: &mut ViewContext<Self>) {
        use SshProfileEditorAction as Action;
        if self.form.is_none() {
            return;
        }
        // Changes that only touch the form go through this.
        let edit = |me: &mut Self, change: &dyn Fn(&mut EditorForm)| {
            if let Some(form) = &mut me.form {
                change(form);
            }
        };
        match action {
            Action::Save => self.save(ctx),
            Action::Cancel => self.cancel(ctx),
            Action::Escape => self.escape(ctx),
            Action::SelectTab(tab) => self.tab = *tab,
            Action::SetMode(mode) => edit(self, &|form| form.set_mode(*mode)),
            Action::SetAuth(auth) => edit(self, &|form| form.set_auth(*auth)),
            Action::Toggle(field) => edit(self, &|form| form.toggle(*field)),
            Action::Reset(keys) => {
                edit(self, &|form| form.reset(keys));
                self.sync_editors(ctx);
                self.sync_script_rows(ctx);
                self.refresh_dropdowns(ctx);
                self.refresh_secret_states();
            }
            Action::RestoreDefaults => {
                let is_group = self
                    .form
                    .as_ref()
                    .is_some_and(|form| form.kind() == FormKind::Group);
                self.confirm = Some(Confirm {
                    title: if is_group {
                        crate::t!("ssh-profiles-editor-restore-inherited-title")
                    } else {
                        crate::t!("ssh-profiles-editor-restore-defaults-title")
                    },
                    detail: None,
                    accept: crate::t!("common-restore"),
                    cancel: crate::t!("ssh-profiles-editor-keep"),
                    dangerous: true,
                    then: ConfirmThen::RestoreDefaults,
                });
                ctx.focus_self();
            }
            Action::SetGroup(group) => {
                let profiles = SshProfiles::handle(ctx);
                if let Some(form) = &mut self.form {
                    form.set_group(profiles.as_ref(ctx).document(), group);
                }
                self.sync_editors(ctx);
                self.sync_script_rows(ctx);
                self.refresh_dropdowns(ctx);
                self.refresh_secret_states();
            }
            Action::NewGroup => self.open_prompt(
                PromptKind::NewGroup,
                crate::t!("ssh-profiles-editor-new-group-title"),
                ctx,
            ),
            Action::SetSessionEnd(behavior) => edit(self, &|form| form.set_session_end(*behavior)),
            Action::SetBackspace(mode) => edit(self, &|form| form.set_backspace(*mode)),
            Action::SetWarnOnClose(warn) => edit(self, &|form| form.set_warn_on_close(*warn)),
            Action::SetJumpHost(id) => edit(self, &|form| form.set_jump_host(id)),
            Action::SetCredential(id) => edit(self, &|form| form.set_credential(id)),
            Action::ManageCredentials => self.open_credentials(ctx),
            Action::SetColor(color) => {
                edit(self, &|form| form.set_color(color));
                self.sync_editors(ctx);
            }
            Action::SetGroupColor(color) => {
                edit(self, &|form| form.set_group_color(color));
                self.sync_editors(ctx);
            }
            Action::ToggleIconBrowser => {
                self.show_icons = !self.show_icons;
                if self.show_icons {
                    ctx.focus(&self.icon_search);
                }
            }
            Action::SetIcon(icon) => {
                edit(self, &|form| form.set_icon(icon));
                self.show_icons = false;
            }
            Action::SetPassword => {
                let title = self
                    .form
                    .as_ref()
                    .map(|form| {
                        crate::t!(
                            "ssh-profiles-editor-password-for",
                            user = form.values().user.clone(),
                            host = form.values().host.clone()
                        )
                    })
                    .unwrap_or_default();
                self.open_prompt(PromptKind::Password, title, ctx);
            }
            Action::ForgetPassword => {
                if let Some(slot) = self.own_password_slot(ctx) {
                    self.forget_secret(&slot);
                }
                self.refresh_secret_states();
            }
            Action::SetRootPassword => {
                let title = self
                    .form
                    .as_ref()
                    .map(|form| {
                        crate::t!(
                            "ssh-profiles-editor-root-password-for",
                            host = form.values().host.clone()
                        )
                    })
                    .unwrap_or_default();
                self.open_prompt(PromptKind::RootPassword, title, ctx);
            }
            Action::ForgetRootPassword => {
                if let Some(slot) = self.root_password_slot() {
                    self.forget_secret(&slot);
                }
                self.refresh_secret_states();
            }
            Action::AddPrivateKey => {
                ctx.open_file_picker(
                    |result, ctx| match result {
                        Ok(paths) => {
                            for path in paths {
                                ctx.dispatch_typed_action(&Action::PrivateKeyPicked(path));
                            }
                        }
                        Err(error) => log::warn!("ssh profiles: file picker failed: {error}"),
                    },
                    FilePickerConfiguration::new(),
                );
            }
            Action::PrivateKeyPicked(path) => {
                edit(self, &|form| form.add_private_key(path));
                self.refresh_secret_states();
            }
            Action::RemovePrivateKey(index) => {
                edit(self, &|form| form.remove_private_key(*index));
                self.refresh_secret_states();
            }
            Action::ForgetPassphrase(index) => {
                let key = self
                    .form
                    .as_ref()
                    .and_then(|form| form.values().private_keys.get(*index).cloned());
                if let Some(key) = key {
                    self.forget_secret(&passphrase_slot(&expand_home(&key)));
                }
                self.refresh_secret_states();
            }
            Action::SetForwardKind(kind) => edit(self, &|form| form.set_forward_kind(*kind)),
            Action::AddForward => self.add_forward(ctx),
            Action::RemoveForward(index) => {
                edit(self, &|form| form.remove_forward(*index));
                self.sync_editors(ctx);
            }
            Action::ToggleAlgorithm(kind, name) => {
                edit(self, &|form| form.toggle_algorithm(*kind, name))
            }
            Action::SetColorScheme(name) => edit(self, &|form| form.set_color_scheme(name)),
            Action::AddScript => {
                edit(self, &|form| form.add_script());
                self.sync_script_rows(ctx);
                if let Some(row) = self.script_rows.last() {
                    ctx.focus(&row.expect);
                }
            }
            Action::RemoveScript(index) => {
                let expect = self
                    .form
                    .as_ref()
                    .and_then(|form| form.scripts().get(*index))
                    .map(|script| script.expect.clone());
                if let Some(expect) = expect {
                    self.confirm = Some(Confirm {
                        title: crate::t!("ssh-profiles-editor-delete-script-title"),
                        detail: (!expect.is_empty()).then_some(expect),
                        accept: crate::t!("common-delete"),
                        cancel: crate::t!("ssh-profiles-editor-keep"),
                        dangerous: true,
                        then: ConfirmThen::RemoveScript(*index),
                    });
                    ctx.focus_self();
                }
            }
            Action::MoveScript(index, delta) => {
                edit(self, &|form| form.move_script(*index, *delta));
                self.sync_script_rows(ctx);
            }
            Action::ToggleScriptRegex(index) => {
                edit(self, &|form| form.toggle_script_regex(*index))
            }
            Action::ToggleScriptOptional(index) => {
                edit(self, &|form| form.toggle_script_optional(*index))
            }
            Action::PromptSubmit => self.submit_prompt(ctx),
            Action::PromptCancel => self.cancel_prompt(ctx),
            Action::ConfirmAccept => self.accept_confirm(ctx),
            Action::ConfirmCancel => self.cancel_confirm(ctx),
            Action::CredentialAdd => {
                if let Some(manager) = &mut self.credentials {
                    let id = uuid::Uuid::new_v4().to_string();
                    manager.added.push(id.clone());
                    manager.items.push(SharedCredential {
                        id,
                        ..Default::default()
                    });
                    manager.selected = Some(manager.items.len() - 1);
                }
                self.sync_credential_editors(ctx);
                self.refresh_secret_states();
                ctx.focus(&self.credential_editors[0]);
            }
            Action::CredentialSelect(index) => {
                if let Some(manager) = &mut self.credentials {
                    manager.selected = Some(*index);
                }
                self.sync_credential_editors(ctx);
                self.refresh_secret_states();
            }
            Action::CredentialSetKind(kind) => {
                if let Some(manager) = &mut self.credentials {
                    if let Some(credential) = manager
                        .selected
                        .and_then(|index| manager.items.get_mut(index))
                    {
                        credential.kind = *kind;
                    }
                }
                self.refresh_secret_states();
            }
            Action::CredentialPickKey => {
                ctx.open_file_picker(
                    |result, ctx| match result {
                        Ok(paths) => {
                            if let Some(path) = paths.into_iter().next() {
                                ctx.dispatch_typed_action(&Action::CredentialKeyPicked(path));
                            }
                        }
                        Err(error) => log::warn!("ssh profiles: file picker failed: {error}"),
                    },
                    FilePickerConfiguration::new(),
                );
            }
            Action::CredentialKeyPicked(path) => {
                let editor = self.credential_editors[2].clone();
                set_text(&editor, path, ctx);
            }
            Action::CredentialSetSecret => {
                let title = match self.selected_credential() {
                    Some(credential) if credential.kind == CredentialKind::Key => {
                        crate::t!("ssh-profiles-editor-private-key-passphrase")
                    }
                    Some(credential) => crate::t!(
                        "ssh-profiles-editor-credential-password-for",
                        user = credential.username.clone()
                    ),
                    None => return,
                };
                self.open_prompt(PromptKind::CredentialSecret, title, ctx);
            }
            Action::CredentialForgetSecret => {
                if let Some(credential) = self.selected_credential().cloned() {
                    self.forget_secret(&Self::credential_slot(&credential));
                    // A passphrase saved before keys had slots of their own.
                    self.forget_secret(&(credential.id.clone(), SecretKind::Passphrase));
                }
                self.refresh_secret_states();
            }
            Action::CredentialDelete => {
                if let Some(credential) = self.selected_credential() {
                    let name = if credential.label.is_empty() {
                        credential.username.clone()
                    } else {
                        credential.label.clone()
                    };
                    self.confirm = Some(Confirm {
                        title: crate::t!("ssh-profiles-editor-delete-title", name = name),
                        detail: None,
                        accept: crate::t!("common-delete"),
                        cancel: crate::t!("ssh-profiles-editor-keep"),
                        dangerous: true,
                        then: ConfirmThen::DeleteCredential,
                    });
                    ctx.focus_self();
                }
            }
            Action::CredentialsDone => self.close_credentials(true, ctx),
            Action::CredentialsCancel => self.close_credentials(false, ctx),
        }
        ctx.notify();
    }
}

#[cfg(test)]
#[path = "editor_tests.rs"]
mod tests;
