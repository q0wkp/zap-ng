// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The ssh command line that connects to a profile.

use std::borrow::Cow;
use std::collections::HashSet;

use super::document::{CredentialKind, Profile, ProfilesDocument, ResolvedProfile};
use super::settings::{AuthMethod, ConnectionMode, ForwardType, ResolvedSettings};

/// Who to log in as.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoginUser {
    /// The profile names nobody: the user is asked on every connection.
    Ask,
    Named(String),
}

/// Reads a profile's user setting. `$NAME` stands for the environment variable `NAME`, and for
/// itself when the variable is not set.
pub fn login_user(setting: &str, env: impl Fn(&str) -> Option<String>) -> LoginUser {
    if setting.is_empty() {
        return LoginUser::Ask;
    }
    match setting.strip_prefix('$') {
        Some(name) => LoginUser::Named(env(name).unwrap_or_else(|| setting.to_string())),
        None => LoginUser::Named(setting.to_string()),
    }
}

/// Whether the user has to be asked who to log in as before connecting to `profile`: it
/// names nobody, and neither a shared credential nor ssh's own configuration does.
pub fn asks_for_user(document: &ProfilesDocument, profile: &ResolvedProfile) -> bool {
    if profile.openssh_alias.is_some() {
        return false;
    }
    let from_credential = document
        .credential(&profile.settings.credential)
        .is_some_and(|credential| !credential.username.is_empty());
    !from_credential
        && login_user(&profile.settings.user, |name| std::env::var(name).ok()) == LoginUser::Ask
}

/// What a connection needs besides the profile.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CommandOptions {
    /// Check host keys, asking about an unknown one. Off, every key is accepted and none kept.
    pub verify_host_keys: bool,
    /// The socket a profile's connections share, with ssh's `%` tokens, used when the profile
    /// reuses its session.
    pub control_path: Option<String>,
    /// The program that connects through a SOCKS or HTTP proxy, called as
    /// `<program> ssh-proxy <socks5|http> <proxy host> <proxy port> %h %p`. Without it, `nc`
    /// is used.
    pub proxy_helper: Option<String>,
    /// The agent's socket, in place of `SSH_AUTH_SOCK`.
    pub agent_path: String,
    /// The socket of this one connection, used when the profile does not share its
    /// connection: nothing else connects over it, but the connection can be told through it
    /// to forward ports while it runs.
    pub own_control_path: Option<String>,
    /// The file host keys are checked against and recorded in, in place of ssh's own choice.
    pub known_hosts_file: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CommandError {
    #[error("No host")]
    NoHost,
    #[error("{host}: jump host \"{id}\" not found in your config")]
    JumpHostNotFound { host: String, id: String },
    #[error("{host}: its jump hosts lead back to it")]
    JumpHostLoop { host: String },
}

/// An ssh invocation: the variables to set for it and its arguments.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SshCommand {
    pub env: Vec<(String, String)>,
    pub args: Vec<String>,
}

fn shell_quote(text: &str) -> String {
    shell_escape::unix::escape(Cow::Borrowed(text)).into_owned()
}

impl SshCommand {
    /// The command as a line for a POSIX shell.
    pub fn shell_line(&self) -> String {
        let mut words: Vec<String> = self
            .env
            .iter()
            .map(|(name, value)| format!("{name}={}", shell_quote(value)))
            .collect();
        words.push("ssh".to_string());
        words.extend(self.args.iter().map(|arg| shell_quote(arg)));
        words.join(" ")
    }
}

fn option(args: &mut Vec<String>, name: &str, value: impl std::fmt::Display) {
    args.push("-o".to_string());
    args.push(format!("{name}={value}"));
}

/// Milliseconds as the whole seconds ssh takes, at least one.
pub(crate) fn seconds(milliseconds: u32) -> u32 {
    ((milliseconds as f64 / 1000.0).round() as u32).max(1)
}

/// A key as the profile names it, as a path for ssh.
pub(super) fn key_path(key: &str) -> &str {
    key.strip_prefix("file://").unwrap_or(key)
}

fn bracketed(host: &str) -> String {
    if host.contains(':') {
        format!("[{host}]")
    } else {
        host.to_string()
    }
}

/// What an ssh invocation is for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Purpose {
    /// A session in a terminal.
    Session,
    /// A hop that only carries the connection to the next host.
    Hop,
    /// The SFTP subsystem, spoken over ssh's input and output.
    Sftp,
    /// One command run on the host without a terminal, its output read by the caller.
    Command,
    /// A connection that only forwards ports, with no command and no terminal (`-N`).
    Forward,
}

impl Purpose {
    /// Whether the connection carries nothing but its own traffic: no terminal, no
    /// forwards, no X11 or agent.
    fn is_plain(self) -> bool {
        matches!(self, Purpose::Sftp | Purpose::Command)
    }
}

/// What keeps a connection that only forwards ports to its forwards, whatever ssh's own
/// configuration says for the host, and makes it end when one of them cannot be set up, so
/// that the failure is seen.
const FORWARD_OPTIONS: [(&str, &str); 6] = [
    ("ForwardX11", "no"),
    ("ForwardAgent", "no"),
    ("PermitLocalCommand", "no"),
    ("RemoteCommand", "none"),
    ("RequestTTY", "no"),
    ("ExitOnForwardFailure", "yes"),
];

/// How often a connection that only forwards ports checks the server is there, when the
/// profile says nothing, so that a dropped connection ends and is made again.
const FORWARD_KEEPALIVE: (&str, &str) = ("15", "3");

/// What keeps the connection of the SFTP subsystem to the file transfer alone, whatever ssh's
/// own configuration says for the host: as OpenSSH's `sftp` and `scp` start their ssh.
const SFTP_OPTIONS: [(&str, &str); 6] = [
    ("ForwardX11", "no"),
    ("ForwardAgent", "no"),
    ("ClearAllForwardings", "yes"),
    ("PermitLocalCommand", "no"),
    ("RemoteCommand", "none"),
    ("RequestTTY", "no"),
];

struct Builder<'a> {
    document: &'a ProfilesDocument,
    builtins: &'a [Profile],
    options: &'a CommandOptions,
    /// The ports a connection that only forwards carries.
    forwards: &'a [super::settings::ForwardedPort],
}

impl Builder<'_> {
    fn find(&self, id: &str) -> Option<&Profile> {
        self.document.profile(id).or_else(|| {
            self.builtins
                .iter()
                .find(|profile| !id.is_empty() && profile.id == id)
        })
    }

    /// The options that say how to authenticate, and the user and keys a shared credential
    /// puts in place of the profile's.
    fn authentication(
        &self,
        settings: &ResolvedSettings,
        user: &mut Option<String>,
        args: &mut Vec<String>,
    ) {
        let mut auth = settings.auth;
        let mut keys: Vec<String> = settings.private_keys.clone();
        if let Some(credential) = self.document.credential(&settings.credential) {
            if !credential.username.is_empty() {
                *user = Some(credential.username.clone());
            }
            match credential.kind {
                CredentialKind::Password => auth = AuthMethod::Password,
                CredentialKind::Key => {
                    auth = AuthMethod::PublicKey;
                    keys = vec![credential.key_path.clone()];
                }
            }
        }
        match auth {
            AuthMethod::Auto => {}
            AuthMethod::Password => option(args, "PreferredAuthentications", "password"),
            AuthMethod::PublicKey => option(args, "PreferredAuthentications", "publickey"),
            AuthMethod::Agent => {
                option(args, "PreferredAuthentications", "publickey");
                option(args, "IdentityFile", "none");
                option(args, "IdentitiesOnly", "no");
            }
            AuthMethod::KeyboardInteractive => {
                option(args, "PreferredAuthentications", "keyboard-interactive");
            }
        }
        if matches!(auth, AuthMethod::Auto | AuthMethod::PublicKey) {
            for key in keys.iter().filter(|key| !key.is_empty()) {
                args.push("-i".to_string());
                args.push(key_path(key).to_string());
            }
        }
        if !self.options.agent_path.is_empty()
            && matches!(auth, AuthMethod::Auto | AuthMethod::Agent)
        {
            option(args, "IdentityAgent", &self.options.agent_path);
        }
    }

    /// The command that stands in for the network connection, when the profile has one.
    fn proxy_command(
        &self,
        profile: &ResolvedProfile,
        visiting: &mut HashSet<String>,
    ) -> Result<Option<String>, CommandError> {
        let settings = &profile.settings;
        let helper =
            |kind: &str, flag: &str, host: &str, port: u16| match &self.options.proxy_helper {
                Some(program) => format!(
                    "{} ssh-proxy {kind} {} {port} %h %p",
                    shell_quote(program).replace('%', "%%"),
                    shell_quote(host).replace('%', "%%"),
                ),
                None => format!(
                    "nc -X {flag} -x {}:{port} %h %p",
                    shell_quote(&bracketed(host)).replace('%', "%%"),
                ),
            };
        Ok(match settings.connection_mode() {
            ConnectionMode::Direct => None,
            ConnectionMode::ProxyCommand => Some(settings.proxy_command.clone()),
            ConnectionMode::SocksProxy => Some(helper(
                "socks5",
                "5",
                &settings.socks_proxy_host,
                settings.socks_port(),
            )),
            ConnectionMode::HttpProxy => Some(helper(
                "http",
                "connect",
                &settings.http_proxy_host,
                settings.http_port(),
            )),
            ConnectionMode::JumpHost => {
                let not_found = || CommandError::JumpHostNotFound {
                    host: settings.host.clone(),
                    id: settings.jump_host.clone(),
                };
                let jump = self.find(&settings.jump_host).ok_or_else(not_found)?;
                let jump = self.document.resolve(jump);
                let user = match login_user(&jump.settings.user, |name| std::env::var(name).ok()) {
                    LoginUser::Named(user) => Some(user),
                    // Nobody can be asked for a hop's user: ssh picks it.
                    LoginUser::Ask => None,
                };
                let mut command = self.build(&jump, user, Purpose::Hop, visiting)?;
                // The hop only carries the connection: it shares no socket of its own and
                // forwards nothing.
                // `-W` stands before the `--` that ends the options.
                let words: Vec<String> = ["ssh", "-W", "%h:%p"]
                    .into_iter()
                    .map(str::to_string)
                    .chain(
                        command
                            .args
                            .drain(..)
                            .map(|arg| shell_quote(&arg).replace('%', "%%")),
                    )
                    .collect();
                Some(words.join(" "))
            }
        })
    }

    fn build(
        &self,
        profile: &ResolvedProfile,
        user: Option<String>,
        purpose: Purpose,
        visiting: &mut HashSet<String>,
    ) -> Result<SshCommand, CommandError> {
        let settings = &profile.settings;
        let key = if profile.id.is_empty() {
            format!("\0{}", profile.name)
        } else {
            profile.id.clone()
        };
        if !visiting.insert(key.clone()) {
            return Err(CommandError::JumpHostLoop {
                host: settings.host.clone(),
            });
        }
        let mut command = SshCommand::default();
        let args = &mut command.args;

        if purpose.is_plain() {
            // ssh keeps the first value it gets for an option: these come before the rest.
            for (name, value) in SFTP_OPTIONS {
                option(args, name, value);
            }
        }
        if purpose == Purpose::Forward {
            for (name, value) in FORWARD_OPTIONS {
                option(args, name, value);
            }
            args.push("-v".to_string());
            args.push("-N".to_string());
        }
        if !self.options.verify_host_keys {
            option(args, "StrictHostKeyChecking", "no");
            option(args, "UserKnownHostsFile", "/dev/null");
        } else if let Some(file) = &self.options.known_hosts_file {
            option(args, "UserKnownHostsFile", file);
        }
        if matches!(purpose, Purpose::Hop | Purpose::Forward) {
            // A hop only carries the connection; a forward holds its ports on a connection
            // of its own, which no session's end takes down.
            option(args, "ControlPath", "none");
        }

        if let Some(alias) = &profile.openssh_alias {
            // ssh's own configuration says everything about this host.
            if purpose == Purpose::Sftp {
                args.push("-s".to_string());
            }
            args.extend(profile.ssh_options.iter().cloned());
            if purpose == Purpose::Forward {
                // After the user's own options, which come first and so win.
                option(args, "ServerAliveInterval", FORWARD_KEEPALIVE.0);
                option(args, "ServerAliveCountMax", FORWARD_KEEPALIVE.1);
                for forward in self.forwards {
                    args.extend(forward_args(forward));
                }
            }
            args.push(alias.clone());
            if purpose == Purpose::Sftp {
                args.push("sftp".to_string());
            }
            visiting.remove(&key);
            return Ok(command);
        }
        if settings.host.trim().is_empty()
            && settings.connection_mode() != ConnectionMode::ProxyCommand
        {
            return Err(CommandError::NoHost);
        }

        let mut user = user;
        self.authentication(settings, &mut user, args);

        if settings.keepalive_interval > 0 {
            option(
                args,
                "ServerAliveInterval",
                seconds(settings.keepalive_interval),
            );
            option(args, "ServerAliveCountMax", settings.keepalive_count_max);
        } else if purpose == Purpose::Forward {
            option(args, "ServerAliveInterval", FORWARD_KEEPALIVE.0);
            option(args, "ServerAliveCountMax", FORWARD_KEEPALIVE.1);
        }
        if settings.ready_timeout > 0 {
            option(args, "ConnectTimeout", seconds(settings.ready_timeout));
        }
        if settings.skip_banner && purpose != Purpose::Forward {
            option(args, "LogLevel", "ERROR");
        }
        for (name, list) in [
            ("KexAlgorithms", &settings.kex),
            ("HostKeyAlgorithms", &settings.host_key),
            ("Ciphers", &settings.cipher),
            ("MACs", &settings.hmac),
        ] {
            if !list.is_empty() {
                option(args, name, list.join(","));
            }
        }
        if !settings.compression.is_empty() {
            let on = settings.compression.iter().any(|name| name != "none");
            option(args, "Compression", if on { "yes" } else { "no" });
        }
        if let Some(proxy) = self.proxy_command(profile, visiting)? {
            option(args, "ProxyCommand", proxy);
        }

        if purpose == Purpose::Session {
            if settings.x11 {
                args.push("-X".to_string());
            }
            if settings.agent_forward {
                args.push("-A".to_string());
            }
            for forward in &settings.forwarded_ports {
                args.extend(forward_args(forward));
            }
        }
        if purpose == Purpose::Forward {
            for forward in self.forwards {
                args.extend(forward_args(forward));
            }
        }
        if !matches!(purpose, Purpose::Hop | Purpose::Forward) {
            if let (Some(path), true) = (&self.options.control_path, settings.reuse_session) {
                // The first session becomes the shared connection, the later ones go over
                // it, and it closes shortly after the last of them has ended.
                option(args, "ControlMaster", "auto");
                option(args, "ControlPath", path);
                option(args, "ControlPersist", "5");
            } else if let Some(path) = &self.options.own_control_path {
                // The connection listens at a socket of its own and ends with its session.
                option(args, "ControlMaster", "auto");
                option(args, "ControlPath", path);
                option(args, "ControlPersist", "no");
            }
        }
        if purpose == Purpose::Session {
            command
                .env
                .push(("TERM".to_string(), settings.term_or_default().to_string()));
        }

        let args = &mut command.args;
        if settings.port != 22 {
            args.push("-p".to_string());
            args.push(settings.port.to_string());
        }
        if let Some(user) = user.filter(|user| !user.is_empty()) {
            args.push("-l".to_string());
            args.push(user);
        }
        if purpose == Purpose::Sftp {
            args.push("-s".to_string());
        }
        // What follows is the host even when it starts with a dash.
        args.push("--".to_string());
        args.push(settings.host.trim().to_string());
        if purpose == Purpose::Sftp {
            // With `-s`, what follows the host names the subsystem.
            args.push("sftp".to_string());
        }
        visiting.remove(&key);
        Ok(command)
    }
}

/// The ssh invocation that opens a session on `profile`, logging in as `user` (`None` leaves
/// the user to ssh). `builtins` are the profiles a jump host may also name.
pub fn ssh_command(
    document: &ProfilesDocument,
    builtins: &[Profile],
    profile: &ResolvedProfile,
    user: Option<String>,
    options: &CommandOptions,
) -> Result<SshCommand, CommandError> {
    let builder = Builder {
        document,
        builtins,
        options,
        forwards: &[],
    };
    builder.build(profile, user, Purpose::Session, &mut HashSet::new())
}

/// The ssh invocation that connects to `profile`'s host only to forward `forwards`: no
/// command, no terminal, a connection of its own, and the debug output (`-v`) the port
/// forwarding panel shows. It ends when a forward cannot be set up, and checks the server is
/// there every 15 seconds unless the profile says otherwise.
pub fn forward_command(
    document: &ProfilesDocument,
    builtins: &[Profile],
    profile: &ResolvedProfile,
    user: Option<String>,
    options: &CommandOptions,
    forwards: &[super::settings::ForwardedPort],
) -> Result<SshCommand, CommandError> {
    let builder = Builder {
        document,
        builtins,
        options,
        forwards,
    };
    builder.build(profile, user, Purpose::Forward, &mut HashSet::new())
}

/// The ssh invocation that opens the SFTP subsystem on `profile`, to be spoken to over its
/// input and output. It reaches the host as a session does (the same user, keys, jump host or
/// proxy, and the connection the profile's sessions share), and leaves out what only a session
/// needs: the forwarded ports, X11, the agent and the terminal.
pub fn sftp_command(
    document: &ProfilesDocument,
    builtins: &[Profile],
    profile: &ResolvedProfile,
    user: Option<String>,
    options: &CommandOptions,
) -> Result<SshCommand, CommandError> {
    let builder = Builder {
        document,
        builtins,
        options,
        forwards: &[],
    };
    builder.build(profile, user, Purpose::Sftp, &mut HashSet::new())
}

/// The ssh invocation that runs `remote` on `profile`'s host and ends with it, its output
/// read by the caller. It reaches the host as `sftp_command` does (the same user, keys,
/// jump host or proxy, and the connection the profile's sessions share), with no terminal.
pub fn remote_command(
    document: &ProfilesDocument,
    builtins: &[Profile],
    profile: &ResolvedProfile,
    user: Option<String>,
    options: &CommandOptions,
    remote: &str,
) -> Result<SshCommand, CommandError> {
    let builder = Builder {
        document,
        builtins,
        options,
        forwards: &[],
    };
    let mut command = builder.build(profile, user, Purpose::Command, &mut HashSet::new())?;
    command.args.push(remote.to_string());
    Ok(command)
}

/// The control socket shared by the sessions of `profile` logged in as `user`, inside
/// `directory`: a short name made of letters and digits, so that it fits a socket's path and
/// every place the path is written to.
pub fn control_path(directory: &str, profile: &ResolvedProfile, user: Option<&str>) -> String {
    use sha2::{Digest, Sha256};
    let settings = &profile.settings;
    let identity = if profile.id.is_empty() {
        format!("{}:{}", settings.host, settings.port)
    } else {
        profile.id.clone()
    };
    let digest = Sha256::digest(format!("{identity}\n{}", user.unwrap_or_default()).as_bytes());
    let name: String = digest
        .iter()
        .take(8)
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!("{}/zap-ng-{name}", directory.trim_end_matches('/'))
}

/// The control socket of one connection that shares it with no other, inside `directory`:
/// named after `nonce`, which the caller makes anew for every connection.
pub fn own_control_path(directory: &str, nonce: &str) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(format!("own\n{nonce}").as_bytes());
    let name: String = digest
        .iter()
        .take(8)
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!("{}/zap-ng-{name}", directory.trim_end_matches('/'))
}

/// What is typed after login to change to the profile's directory, when it names one.
pub fn change_directory_line(settings: &ResolvedSettings) -> Option<String> {
    if settings.cwd.is_empty() {
        return None;
    }
    // The leading space keeps the line out of the shell's history where the shell is set so.
    Some(format!(" cd -- {}", shell_quote(&settings.cwd)))
}

/// What is typed once the remote shell is ready, as one line: the login scripts that wait
/// for nothing, the change of directory, and the attach to the profile's zmx session.
pub fn after_login_line(settings: &ResolvedSettings) -> Option<String> {
    let mut parts = login_parts(settings);
    let session = settings.zmx_session.trim();
    if !session.is_empty() {
        parts.push(format!("zmx attach {}", shell_quote(session)));
    }
    (!parts.is_empty()).then(|| parts.join("; "))
}

/// The line that attaches to the zmx session `full_name`, a name as zmx reports it, with
/// its prefix: zmx is told to add none.
pub fn zmx_reattach_line(full_name: &str) -> String {
    format!("ZMX_SESSION_PREFIX= zmx attach {}", shell_quote(full_name))
}

/// What is typed once the remote shell of a connection made again is ready, to get back to
/// the zmx session `full_name` the lost connection was attached to: the profile's line,
/// attaching to that session in place of the profile's, or, without `with_profile_line`,
/// the attach alone.
pub fn reattach_after_login_line(
    settings: &ResolvedSettings,
    full_name: &str,
    with_profile_line: bool,
) -> String {
    let mut parts = if with_profile_line {
        login_parts(settings)
    } else {
        Vec::new()
    };
    parts.push(zmx_reattach_line(full_name));
    parts.join("; ")
}

/// The login scripts that wait for nothing, and the change of directory.
fn login_parts(settings: &ResolvedSettings) -> Vec<String> {
    let mut parts: Vec<String> = settings
        .scripts
        .iter()
        .take_while(|script| script.expect.is_empty())
        .map(|script| {
            super::login_script::unescape(&script.send)
                .trim()
                .to_string()
        })
        .filter(|send| !send.is_empty())
        .collect();
    parts.extend(change_directory_line(settings));
    parts
}

/// The arguments for `ssh -O forward` or `-O cancel` that add or remove `forward` on a live
/// connection.
pub fn forward_args(forward: &super::settings::ForwardedPort) -> Vec<String> {
    let listen = format!("{}:{}", bracketed(&forward.host), forward.port);
    let target = format!(
        "{}:{}",
        bracketed(&forward.target_address),
        forward.target_port
    );
    match forward.kind {
        ForwardType::Local => vec!["-L".to_string(), format!("{listen}:{target}")],
        ForwardType::Remote => vec!["-R".to_string(), format!("{listen}:{target}")],
        ForwardType::Dynamic => vec!["-D".to_string(), listen],
    }
}

/// What a live connection can be told through its control socket.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControlOperation {
    /// Whether the connection is there.
    Check,
    Forward,
    Cancel,
    /// End the connection.
    Exit,
}

/// The arguments of the ssh that tells the connection listening at `control_path` to do
/// `operation`; `forward` is the port to add or remove. ssh's configuration files are left
/// out of it, so that forwards they name are neither added nor removed along with it.
pub fn control_args(
    control_path: &str,
    operation: ControlOperation,
    forward: Option<&super::settings::ForwardedPort>,
) -> Vec<String> {
    let mut args = vec![
        "-F".to_string(),
        "/dev/null".to_string(),
        "-S".to_string(),
        control_path.to_string(),
        "-O".to_string(),
        match operation {
            ControlOperation::Check => "check",
            ControlOperation::Forward => "forward",
            ControlOperation::Cancel => "cancel",
            ControlOperation::Exit => "exit",
        }
        .to_string(),
    ];
    if matches!(
        operation,
        ControlOperation::Forward | ControlOperation::Cancel
    ) {
        args.extend(forward.map(forward_args).unwrap_or_default());
    }
    // ssh wants a host named; with the socket given, it stands for nothing.
    args.push("zap-ng".to_string());
    args
}

/// The arguments of the ssh that runs `remote` over the live connection listening at
/// `control_path`, without a terminal, and never connecting anew: with the connection gone
/// it fails at once instead of asking anything.
pub fn control_command_args(control_path: &str, remote: &str) -> Vec<String> {
    vec![
        "-F".to_string(),
        "/dev/null".to_string(),
        "-S".to_string(),
        control_path.to_string(),
        "-o".to_string(),
        "ControlMaster=no".to_string(),
        "-o".to_string(),
        "BatchMode=yes".to_string(),
        "-T".to_string(),
        // ssh wants a host named; with the socket given, it stands for nothing.
        "zap-ng".to_string(),
        remote.to_string(),
    ]
}

#[cfg(test)]
#[path = "command_tests.rs"]
mod tests;
