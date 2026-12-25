use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{ErrorKind, Write as _};
use std::path::Path;

use anyhow::{Context as _, Result};

const GEMINI_API_KEY_ENV: &str = "GEMINI_API_KEY";

/// The settings of a CLI that sends its model requests to the Gemini API with `GEMINI_API_KEY`.
const GEMINI_PROVIDER_SETTINGS: &str = "{\n  \"modelProvider\": \"gemini\"\n}\n";

/// Antigravity reads its model provider only from the user's `.gemini` tree, which the user's own
/// `agy` sessions share, so it is set up here only for a CLI that has no settings yet.
pub(super) fn prepare_antigravity_environment_config(
    home_dir: &Path,
    resolved_env_vars: &HashMap<OsString, OsString>,
) -> Result<()> {
    if !has_gemini_api_key(
        resolved_env_vars,
        std::env::var_os(GEMINI_API_KEY_ENV).as_deref(),
    ) {
        return Ok(());
    }
    create_antigravity_settings(&home_dir.join(".gemini/antigravity-cli/settings.json"))
}

/// Whether the agent will find a Gemini API key, in the run's variables or in the inherited ones.
fn has_gemini_api_key(
    resolved_env_vars: &HashMap<OsString, OsString>,
    inherited: Option<&OsStr>,
) -> bool {
    resolved_env_vars
        .get(OsStr::new(GEMINI_API_KEY_ENV))
        .map(OsString::as_os_str)
        .or(inherited)
        .is_some_and(|key| !key.is_empty())
}

/// Selects the Gemini provider, without which the CLI ignores `GEMINI_API_KEY`, in a new settings
/// file. An existing file is left as it is, also when it names no provider: that means the user
/// signed in with an account, and selecting the key would move their own sessions to its billing
/// and stop `agy` from starting in a shell without the key.
fn create_antigravity_settings(settings_path: &Path) -> Result<()> {
    if let Some(parent) = settings_path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("Failed to create {}", parent.display()))?;
    }
    match fs::File::create_new(settings_path) {
        Ok(mut file) => {
            file.write_all(GEMINI_PROVIDER_SETTINGS.as_bytes())
                .with_context(|| format!("Failed to write {}", settings_path.display()))?;
            log::info!(
                "Created {} to have Antigravity use {GEMINI_API_KEY_ENV}",
                settings_path.display()
            );
            Ok(())
        }
        Err(error) if error.kind() == ErrorKind::AlreadyExists => Ok(()),
        Err(error) => {
            Err(error).with_context(|| format!("Failed to create {}", settings_path.display()))
        }
    }
}

#[cfg(test)]
#[path = "antigravity_tests.rs"]
mod tests;
