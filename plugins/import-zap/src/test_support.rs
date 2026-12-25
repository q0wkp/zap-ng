// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! What the tests of the steps share.

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::migrations::{migrate, ConfigFile, ConfigFiles, Machine};
use crate::progress::Progress;

/// For a test that does not look at the progress.
pub fn unheard() -> Progress<'static> {
    Progress::new(&|_, _, _| {})
}

/// The configuration files in a home directory, as on Linux, read and written where they are.
pub struct PlainFiles<'a>(pub &'a Path);

impl PlainFiles<'_> {
    fn path(&self, file: ConfigFile) -> PathBuf {
        self.0.join(match file {
            ConfigFile::Settings => ".config/zap-ng/settings.toml",
            ConfigFile::ZapNg => ".config/zap-ng/zap-ng.toml",
            ConfigFile::SshProfiles => ".config/zap-ng/ssh-profiles.toml",
            ConfigFile::SshManager => ".config/zap-ng/ssh/manager.toml",
            ConfigFile::ImportedSettings => ".config/zap/settings.toml",
        })
    }
}

impl ConfigFiles for PlainFiles<'_> {
    fn read(&self, file: ConfigFile) -> Result<Option<String>, String> {
        let path = self.path(file);
        path.exists()
            .then(|| {
                let name = path.file_name().unwrap().to_string_lossy().into_owned();
                String::from_utf8(std::fs::read(&path).unwrap())
                    .map_err(|_| format!("{name} is not valid UTF-8 text"))
            })
            .transpose()
    }

    fn replace(&self, files: &[(ConfigFile, String)]) -> Result<(), String> {
        for (file, text) in files {
            let path = self.path(*file);
            std::fs::create_dir_all(path.parent().unwrap())
                .and_then(|()| std::fs::write(path, text))
                .map_err(|error| error.to_string())?;
        }
        Ok(())
    }
}

/// A home directory with ZapNG's directories in it, as on Linux.
pub struct Home {
    directory: tempfile::TempDir,
    /// The secrets of SSH hosts there are to copy, as `<service>/<key>`.
    pub secrets: Vec<String>,
    /// What every copy of a secret fails with, if any does.
    pub keychain_error: Option<String>,
    /// The secrets that were copied.
    pub copied: RefCell<Vec<String>>,
    /// The passphrases that were asked for, each as `<service>/<id> for <key>`.
    pub passphrases_asked_for: RefCell<Vec<String>>,
    /// How much was said to be done, of [`crate::migrations::STEP_SIZE`].
    pub said: RefCell<Vec<u64>>,
    /// The ids whose old passphrases were to be deleted, one entry a call.
    pub deleted: RefCell<Vec<Vec<String>>>,
}

impl Home {
    pub fn new() -> Self {
        let home = Self {
            directory: tempfile::tempdir().unwrap(),
            secrets: Vec::new(),
            keychain_error: None,
            copied: RefCell::default(),
            passphrases_asked_for: RefCell::default(),
            said: RefCell::default(),
            deleted: RefCell::default(),
        };
        for directory in [home.config(), home.state(), home.work_dir()] {
            std::fs::create_dir_all(directory).unwrap();
        }
        home
    }

    pub fn path(&self) -> &Path {
        self.directory.path()
    }

    pub fn config(&self) -> PathBuf {
        self.path().join(".config/zap-ng")
    }

    pub fn state(&self) -> PathBuf {
        self.path().join(".local/state/zap-ng")
    }

    pub fn work_dir(&self) -> PathBuf {
        self.state().join("plugins/import-zap")
    }

    /// Runs the step `number` on `tables` and returns the changes it answers with.
    pub fn run(&self, number: u32, tables: &Value) -> Result<Value, String> {
        let copy_ssh_secret = |service: &str, key: &str| {
            if let Some(error) = &self.keychain_error {
                return Err(error.clone());
            }
            let secret = format!("{service}/{key}");
            let there = self.secrets.contains(&secret);
            if there {
                self.copied.borrow_mut().push(secret);
            }
            Ok(there)
        };
        let copy_ssh_passphrase = |service: &str, id: &str, key: &str| {
            let mut asked = self.passphrases_asked_for.borrow_mut();
            asked.push(format!("{service}/{id} for {key}"));
            Ok(self.secrets.contains(&format!("{service}/{id}:passphrase")))
        };
        let delete_ssh_passphrases = |ids: &[String]| {
            self.deleted.borrow_mut().push(ids.to_vec());
            self.keychain_error.clone().map_or(Ok(()), Err)
        };
        let report = |done: u64, _: u64, _: &str| self.said.borrow_mut().push(done);
        let progress = Progress::new(&report);
        let answer = migrate(
            &Machine {
                home: self.path(),
                work_dir: &self.work_dir(),
                user: "me",
                config_files: &PlainFiles(self.path()),
                progress: &progress,
                copy_ssh_secret: &copy_ssh_secret,
                copy_ssh_passphrase: &copy_ssh_passphrase,
                delete_ssh_passphrases: &delete_ssh_passphrases,
            },
            &json!({"steps": [{"step": number, "data": {"tables": tables}}]}).to_string(),
        )?;
        let mut answer: Value = serde_json::from_str(&answer).unwrap();
        let step = &mut answer["steps"][0];
        match step.get("error") {
            Some(error) => Err(error.as_str().unwrap().to_owned()),
            None => Ok(step["data"]["changes"].take()),
        }
    }
}
