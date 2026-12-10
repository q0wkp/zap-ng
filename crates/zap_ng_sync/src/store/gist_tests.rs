// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

#[test]
fn file_names_round_trip() {
    assert_eq!(file_name("objects/abc.bin"), "objects~abc.bin");
    assert_eq!(key_of("objects~abc.bin"), "objects/abc.bin");
}

#[test]
fn preconditions() {
    let v = Version("a".into());
    assert!(holds(&Precondition::Any, None));
    assert!(holds(&Precondition::Absent, None));
    assert!(!holds(&Precondition::Absent, Some(&v)));
    assert!(holds(&Precondition::Matches(v.clone()), Some(&v)));
    assert!(!holds(
        &Precondition::Matches(Version("b".into())),
        Some(&v)
    ));
    assert!(!holds(&Precondition::Matches(v), None));
}
