// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by q0wkp in 2026: removed the WSL distro handling, so SSH commands always run with the local ssh.

use std::any::Any;
use std::collections::HashMap;
use std::path::PathBuf;

use anyhow::{Result, anyhow};
use async_trait::async_trait;
use cloud_object_models::EnvVarValue;
use command::r#async::Command;
use itertools::Itertools as _;
use warp_terminal::shell::{Shell, shell_escape_single_quotes};

use super::{CommandExecutor, CommandOutput};
use crate::env_vars::serialize_variables_for_shell;

/// `CommandExecutor` implementation that executes the given `command` in a forked process
/// that establishes a one-off SSH session with the same remote host as the active SSH session
/// using SSH's ControlMaster/ControlPath feature. This is typically used to run generator
/// commands for remote SSH sessions.
#[derive(Debug)]
pub struct RemoteCommandExecutor {
    control_socket_path: PathBuf,
}

impl RemoteCommandExecutor {
    pub fn new(control_socket_path: PathBuf) -> Self {
        Self {
            control_socket_path,
        }
    }
}

#[async_trait]
impl CommandExecutor for RemoteCommandExecutor {
    async fn execute_command(
        &self,
        command: &str,
        shell: &Shell,
        current_directory_path: Option<&str>,
        environment_variables: Option<HashMap<String, String>>,
    ) -> Result<CommandOutput> {
        // We can't use `.env` and `.current_dir` here to set the PATH and current dir respectively
        // since this is run locally. We just need the subprocess to send the bytes over the
        // ssh connection. That's why we explicitly set the path and cwd as part of command_str.
        let mut command_str = String::new();
        if let Some(environment_variables) = environment_variables {
            let env_vars = environment_variables
                .into_iter()
                .map(|(key, value)| (key, EnvVarValue::Constant(value)))
                .collect_vec();
            let env_vars_str = serialize_variables_for_shell(
                env_vars.iter().map(|(key, value)| (key.as_str(), value)),
                shell.shell_type(),
            );
            command_str.push_str(&env_vars_str);
            command_str.push(';');
        }
        if let Some(current_directory_path) = current_directory_path {
            // Ensure the path escapes embedded single quotes from the remote host's serialized block.
            let escaped_path =
                shell_escape_single_quotes(current_directory_path, shell.shell_type());
            command_str.push_str(&format!("cd '{escaped_path}' && "));
        }
        command_str.push_str(command);

        // ZapNG: the socket of an `ssh` typed inside an SSH session lies on that session's
        // host, and the command goes through that host's SSH extension.
        if let Some(route) = ::remote_server::nested::route_for(&self.control_socket_path) {
            return route
                .run(
                    &command_str,
                    futures::io::empty(),
                    ::remote_server::nested::COMMAND_TIMEOUT,
                )
                .await
                .map(|output| output.into())
                .map_err(|e| anyhow!(e));
        }

        let ssh_args = [
            "-q",
            "-o",
            "PasswordAuthentication=no",
            // Disable X11 forwarding, as none of our background commands
            // should need it, and it can cause warnings to appear in the
            // user's session.
            "-o",
            "ForwardX11=no",
            "-o",
            &format!(
                "ControlPath={}",
                self.control_socket_path
                    .to_str()
                    .ok_or_else(|| anyhow!("socket path must exist"))?
            ),
            "placeholder@placeholder",
            command_str.as_str(),
        ];

        let mut command = Command::new("ssh");

        command.args(ssh_args);
        command
            .kill_on_drop(true)
            .output()
            .await
            .map(|output| output.into())
            .map_err(|e| anyhow!(e))
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    /// The RemoteCommandExecutor can't be run in parallel because a remote box could have a value
    /// of `MaxSessions` (the max number of open sessions for a single connection) that is less than
    /// the number of commands we'd be trying to run in in parallel. Functionally, this would result
    /// in  `channel: open  failed` messages sent back over the PTY in the running sessions.
    fn supports_parallel_command_execution(&self) -> bool {
        false
    }
}
