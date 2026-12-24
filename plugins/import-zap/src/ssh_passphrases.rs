// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Migration 5: the passphrases of private keys that earlier versions kept in ZapNG's keychain
//! service under the id of a profile or a shared credential are deleted. ZapNG keeps one under
//! its key and reads no other, so it asks for the passphrase once more.
//!
//! Zap has a keychain service of its own, which this does not touch.

use crate::migrations::Work;
use crate::ssh_hosts::{every_id, Kept};

pub fn delete_those_under_ids(work: &mut Work) -> Result<(), String> {
    let kept = Kept::read(work.machine.home, work.machine.config_files)?;
    if let Some(error) = kept.unreadable {
        // Its id is not known, so its passphrase would be left behind.
        return Err(error);
    }
    let mut ids = kept.ids;
    ids.extend(every_id(work)?);
    let ids: Vec<String> = ids.into_iter().collect();
    if ids.is_empty() {
        return Ok(());
    }
    (work.machine.delete_ssh_passphrases)(&ids).map_err(|error| {
        format!(
            "the private keys' passphrases that an earlier version saved can't be deleted from \
             the keychain: {error}"
        )
    })
}

#[cfg(test)]
#[path = "ssh_passphrases_tests.rs"]
mod tests;
