// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

//! An in-memory [`BlobStore`]: the reference for how a backend behaves, and the store the sync engine's tests
//! run against.

use std::collections::BTreeMap;
use std::sync::Mutex;

use super::{BlobStore, Listed, Precondition, StoreError, Version, Versioned, check_key};

#[derive(Default)]
pub struct MemoryStore {
    entries: Mutex<BTreeMap<String, (Vec<u8>, u64)>>,
    next_version: Mutex<u64>,
}

impl MemoryStore {
    pub fn new() -> Self {
        Self::default()
    }

    fn bump(&self) -> u64 {
        let mut next = self.next_version.lock().unwrap();
        *next += 1;
        *next
    }
}

fn holds(precondition: &Precondition, current: Option<u64>) -> bool {
    match (precondition, current) {
        (Precondition::Any, _) => true,
        (Precondition::Absent, None) => true,
        (Precondition::Absent, Some(_)) => false,
        (Precondition::Matches(v), Some(current)) => v.0 == current.to_string(),
        (Precondition::Matches(_), None) => false,
    }
}

impl BlobStore for MemoryStore {
    async fn get(&self, key: &str) -> Result<Option<Versioned>, StoreError> {
        check_key(key)?;
        Ok(self
            .entries
            .lock()
            .unwrap()
            .get(key)
            .map(|(data, v)| Versioned {
                data: data.clone(),
                version: Version(v.to_string()),
            }))
    }

    async fn put(
        &self,
        key: &str,
        data: Vec<u8>,
        precondition: Precondition,
    ) -> Result<Version, StoreError> {
        check_key(key)?;
        let version = self.bump();
        let mut entries = self.entries.lock().unwrap();
        if !holds(&precondition, entries.get(key).map(|(_, v)| *v)) {
            return Err(StoreError::Conflict);
        }
        entries.insert(key.to_string(), (data, version));
        Ok(Version(version.to_string()))
    }

    async fn delete(&self, key: &str, precondition: Precondition) -> Result<(), StoreError> {
        check_key(key)?;
        let mut entries = self.entries.lock().unwrap();
        if !holds(&precondition, entries.get(key).map(|(_, v)| *v)) {
            return Err(StoreError::Conflict);
        }
        entries.remove(key);
        Ok(())
    }

    async fn list(&self, prefix: &str) -> Result<Vec<Listed>, StoreError> {
        Ok(self
            .entries
            .lock()
            .unwrap()
            .iter()
            .filter(|(k, _)| k.starts_with(prefix))
            .map(|(k, (_, v))| Listed {
                key: k.clone(),
                version: Version(v.to_string()),
            })
            .collect())
    }
}
