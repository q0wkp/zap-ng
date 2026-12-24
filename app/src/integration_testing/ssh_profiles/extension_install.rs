// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The steps that install the SSH extension over a real ssh connection, on a host that cannot
//! download it. The host is the test's sshd, whose sessions have a home of their own in the
//! sshd's directory: nothing is installed in the user's. The extension is the
//! `zap-ng-integration` built beside the test, packed as a release packs it.

use std::os::unix::fs::DirBuilderExt as _;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::OnceLock;
use std::time::Duration;

use ::remote_server::manager::RemoteServerManager;
use ::remote_server::setup::{self, RemoteArch, RemoteOs};
use command::blocking::Command;
use warpui::integration::TestStep;
use warpui::{SingletonEntity, async_assert};
use zap_ng_components::Package;
use zap_ng_ssh_manager::profiles::TypedKind;

use super::step::{first_view, shot};
use super::typed::{
    HOST_OWN_CONFIG, print_logs, run_and_wait_open, sshd_directory, start_local_sshd, typed_command,
};
use crate::add_on_components::AddOnComponents;
use crate::integration_testing::add_on_components::release_server::{
    Answer, Client, Request, TAG, answer_app, answer_hosts, forget_requests, publish, requests,
    serve_releases,
};
use crate::integration_testing::add_on_components::{package, tamper_with, wait_until_downloaded};
use crate::integration_testing::leftovers;
use crate::integration_testing::terminal::wait_until_bootstrapped_single_pane_for_tab;
use crate::terminal::TerminalView;
use crate::terminal::model::session::command_executor::remote_server_executor::RemoteServerCommandExecutor;

/// Where the extension comes from in the end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExtensionSource {
    /// The settings page stored it before; the network of this computer still works.
    Stored,
    /// Stored before, and this computer has no network either.
    StoredWhileOffline,
    /// Stored before and changed since: this computer downloads it anew.
    TamperedWith,
    /// Not stored: this computer downloads it once the host has failed to.
    DownloadedHere,
}

/// The extension built beside the test's own program.
fn built_extension() -> Option<PathBuf> {
    let program = std::env::current_exe().ok()?;
    let extension = program.parent()?.join("zap-ng-integration");
    extension.is_file().then_some(extension)
}

/// Whether there is an sshd to be the host and an extension to install on it.
pub fn can_install_extension() -> bool {
    super::typed::can_start_local_sshd() && built_extension().is_some()
}

/// The package of the test's host, which is this computer.
fn package_of_this_computer() -> Package {
    static PACKAGE: OnceLock<Package> = OnceLock::new();
    PACKAGE
        .get_or_init(|| {
            let os = if cfg!(target_os = "macos") {
                RemoteOs::MacOs
            } else {
                RemoteOs::Linux
            };
            let arch = if cfg!(target_arch = "aarch64") {
                RemoteArch::Aarch64
            } else {
                RemoteArch::X86_64
            };
            package(os.as_str(), arch.as_str())
        })
        .clone()
}

fn run(command: &mut Command) {
    let status = command
        .stdin(Stdio::null())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status();
    assert!(
        status.as_ref().is_ok_and(|status| status.success()),
        "{command:?} ended with {status:?}"
    );
}

/// The tarball a release would have: the extension, without the symbols a debug build carries.
fn packed_extension(directory: &Path) -> Vec<u8> {
    let extension = built_extension().expect("the extension is built");
    let packed = directory.join("packed");
    std::fs::create_dir(&packed).expect("the directory to pack");
    let name = setup::binary_name();
    run(Command::new("strip")
        .arg("-o")
        .arg(packed.join(name))
        .arg(extension));
    let tarball = directory.join("extension.tar.gz");
    run(Command::new("tar")
        .env("GZIP", "-1")
        .arg("-czf")
        .arg(&tarball)
        .arg("-C")
        .arg(&packed)
        .arg(name));
    let contents = std::fs::read(&tarball).expect("the tarball can be read");
    std::fs::remove_dir_all(&packed).expect("what was packed can be removed");
    std::fs::remove_file(&tarball).expect("the tarball can be removed");
    contents
}

/// The home of the sessions on the test's host.
fn host_home(directory: &Path) -> PathBuf {
    directory.join(leftovers::HOST_HOME)
}

/// Starts the test's host in `directory`, with a home of its own and no extension, and the
/// releases, which the host cannot reach: its connections are never answered. The host, with
/// the extension it comes to run, goes with the test run ([`leftovers`]). The directory has a
/// `.ssh` for this computer's end of the connection.
pub fn start_host_without_downloads(directory: &Path) {
    leftovers::make_directory(directory).expect("the sshd's directory can be made");
    let home = host_home(directory);
    std::fs::create_dir(&home).expect("the host's home can be made");
    std::fs::DirBuilder::new()
        .mode(0o700)
        .create(directory.join(".ssh"))
        .expect("the directory of ssh's sockets can be made");
    // sshd starts every session in the home the system knows, which is the user's.
    for file in [".bash_profile", ".zprofile"] {
        std::fs::write(home.join(file), "cd\n").expect("the host's home can be written");
    }
    let sftp_server = [
        "/usr/libexec/sftp-server",
        "/usr/lib/openssh/sftp-server",
        "/usr/libexec/openssh/sftp-server",
    ]
    .into_iter()
    .find(|path| Path::new(path).is_file())
    .expect("OpenSSH has its sftp-server");
    let config = format!(
        "SetEnv HOME={home} ZMX_DIR={dir}/zmx\nSubsystem sftp cd && exec {sftp_server}\n",
        home = home.display(),
        dir = directory.display()
    );
    std::fs::write(directory.join(HOST_OWN_CONFIG), config).expect("the host's configuration");
    start_local_sshd(directory);

    serve_releases();
    publish(
        &package_of_this_computer(),
        TAG,
        packed_extension(directory),
    );
    answer_hosts(Answer::Silence);
}

/// Where the install script puts the extension on the test's host.
fn installed_extension() -> PathBuf {
    let path = setup::remote_server_binary();
    host_home(sshd_directory()).join(path.trim_start_matches("~/"))
}

/// Downloads the package of the test's host as the settings page does.
fn store_extension() -> Vec<TestStep> {
    vec![
        TestStep::new("Download the extension to this computer").with_action(|app, _, _| {
            let components = app.read(AddOnComponents::handle);
            components.update(app, |components, ctx| {
                components.download(&package_of_this_computer(), ctx);
            });
        }),
        wait_until_downloaded(&package_of_this_computer()),
        TestStep::new("Forget how it came here").with_action(|_, _, _| forget_requests()),
    ]
}

/// What `client` asked the releases for.
fn asked_for(requests: &[Request], client: Client) -> Vec<&str> {
    requests
        .iter()
        .filter(|(asked_by, _)| *asked_by == client)
        .map(|(_, file)| file.as_str())
        .collect()
}

/// An `ssh` typed to a host without the extension, whose own download gets no answer: this
/// computer sends the extension, which then serves the remote shell. The pictures are named
/// after `tag`.
pub fn extension_install_steps(tag: &str, source: ExtensionSource) -> Vec<TestStep> {
    let mut steps = vec![wait_until_bootstrapped_single_pane_for_tab(0)];
    if source != ExtensionSource::DownloadedHere {
        steps.extend(store_extension());
    }
    if source == ExtensionSource::TamperedWith {
        steps.push(tamper_with(&package_of_this_computer()));
    }
    if source == ExtensionSource::StoredWhileOffline {
        steps.push(
            TestStep::new("This computer loses its network")
                .with_action(|_, _, _| answer_app(Answer::HangUp)),
        );
    }
    steps.extend(run_and_wait_open(typed_command("", ""), TypedKind::Shell));
    steps.push(shot(tag, "extension-01-installing"));
    steps.push(
        TestStep::new("The extension serves the remote shell")
            .set_timeout(Duration::from_secs(120))
            .set_on_failure_handler("print the logs", print_logs)
            .add_named_assertion(
                "the shell runs its commands through it",
                |app, window_id| {
                    let terminal = first_view::<TerminalView>(app, window_id);
                    let served = app.read(|ctx| {
                        let view = terminal?.as_ref(ctx);
                        if view.is_long_running() {
                            return None;
                        }
                        let session = view.sessions(ctx).get(view.active_block_session_id()?)?;
                        RemoteServerManager::as_ref(ctx).client_for_session(session.id())?;
                        let executor = session.command_executor();
                        executor
                            .as_any()
                            .downcast_ref::<RemoteServerCommandExecutor>()
                            .map(|_| ())
                    });
                    async_assert!(
                        served.is_some(),
                        "Expected the extension to serve the shell"
                    )
                },
            )
            .set_post_step_pause(Duration::from_secs(1)),
    );
    steps.push(shot(tag, "extension-02-served"));
    steps.push(
        TestStep::new("It came from this computer")
            .add_named_assertion(
                "the host has it, and nothing else of the install",
                |_, _| {
                    let installed = installed_extension();
                    let left: Vec<_> = installed
                        .parent()
                        .and_then(|directory| std::fs::read_dir(directory).ok())
                        .into_iter()
                        .flatten()
                        .flatten()
                        .map(|entry| entry.file_name().to_string_lossy().into_owned())
                        .filter(|name| {
                            name.starts_with(".install.")
                                || name.starts_with(setup::SCP_UPLOAD_TARBALL_NAME)
                        })
                        .collect();
                    async_assert!(
                        installed.is_file() && left.is_empty(),
                        "Expected {} alone, and found {left:?}",
                        installed.display()
                    )
                },
            )
            .add_named_assertion("the releases were asked for no more than needed", {
                move |_, _| {
                    let requests = requests();
                    let by_host = asked_for(&requests, Client::Host);
                    let by_app = asked_for(&requests, Client::App);
                    let app_downloaded = by_app.iter().any(|file| file.ends_with(".tar.gz"));
                    let is_as_expected = !by_host.is_empty()
                        && match source {
                            // Asked only what the release says of the stored file.
                            ExtensionSource::Stored | ExtensionSource::StoredWhileOffline => {
                                !by_app.is_empty() && !app_downloaded
                            }
                            ExtensionSource::TamperedWith | ExtensionSource::DownloadedHere => {
                                app_downloaded
                            }
                        };
                    async_assert!(
                        is_as_expected,
                        "The host asked for {by_host:?}, this computer for {by_app:?}"
                    )
                }
            }),
    );
    steps.push(wait_until_downloaded(&package_of_this_computer()));
    steps
}
