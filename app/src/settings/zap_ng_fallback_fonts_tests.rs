// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use warpui::fonts::FamilyId;

use super::*;

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|name| (*name).to_owned()).collect()
}

#[test]
fn adding_appends_at_the_end() {
    let list = names(&["JetBrains Mono"]);
    assert_eq!(
        with_font_added(&list, "Sarasa Mono SC"),
        names(&["JetBrains Mono", "Sarasa Mono SC"])
    );
}

#[test]
fn adding_skips_blank_names_and_repeats() {
    let list = names(&["Sarasa Mono SC"]);
    assert_eq!(with_font_added(&list, "  "), list);
    assert_eq!(with_font_added(&list, "Sarasa Mono SC"), list);
}

#[test]
fn removing_drops_one_entry() {
    let list = names(&["A", "B", "C"]);
    assert_eq!(with_font_removed(&list, 1), names(&["A", "C"]));
    assert_eq!(with_font_removed(&list, 3), list);
}

#[test]
fn moving_reorders_the_list() {
    let list = names(&["A", "B", "C"]);
    assert_eq!(with_font_moved(&list, 2, 1), names(&["A", "C", "B"]));
    assert_eq!(with_font_moved(&list, 0, 1), names(&["B", "A", "C"]));
    assert_eq!(with_font_moved(&list, 0, 2), names(&["B", "C", "A"]));
    assert_eq!(with_font_moved(&list, 0, 3), list);
}

#[test]
fn resolving_keeps_the_order_and_skips_missing_fonts() {
    let list = names(&["Missing", "Sarasa Mono SC", "", "Noto Sans SC"]);
    let families = resolve_fallback_families(&list, |name| match name {
        "Sarasa Mono SC" => Some(FamilyId(7)),
        "Noto Sans SC" => Some(FamilyId(3)),
        _ => None,
    });
    assert_eq!(families, vec![FamilyId(7), FamilyId(3)]);
}

#[test]
fn resolving_drops_a_family_named_twice() {
    let list = names(&["Sarasa Mono SC", "Sarasa Mono SC "]);
    let families = resolve_fallback_families(&list, |_| Some(FamilyId(7)));
    assert_eq!(families, vec![FamilyId(7)]);
}

#[test]
fn each_font_takes_its_own_list() {
    let lists = fallback_lists_by_family(&[
        (FamilyId(1), &[FamilyId(3), FamilyId(4)]),
        (FamilyId(2), &[FamilyId(4)]),
    ]);
    assert_eq!(lists.len(), 2);
    assert_eq!(lists[&FamilyId(1)], [FamilyId(3), FamilyId(4)]);
    assert_eq!(lists[&FamilyId(2)], [FamilyId(4)]);
}

#[test]
fn an_empty_list_is_left_out() {
    let lists = fallback_lists_by_family(&[(FamilyId(1), &[]), (FamilyId(2), &[FamilyId(4)])]);
    assert_eq!(lists.len(), 1);
    assert_eq!(lists[&FamilyId(2)], [FamilyId(4)]);
    assert!(fallback_lists_by_family(&[(FamilyId(1), &[]), (FamilyId(2), &[])]).is_empty());
}

#[test]
fn one_family_for_two_fonts_takes_the_first_list_then_the_later_ones() {
    let lists = fallback_lists_by_family(&[
        (FamilyId(1), &[FamilyId(3), FamilyId(4)]),
        (FamilyId(1), &[FamilyId(3), FamilyId(4)]),
        (FamilyId(1), &[FamilyId(4), FamilyId(5), FamilyId(1)]),
    ]);
    assert_eq!(lists.len(), 1);
    assert_eq!(lists[&FamilyId(1)], [FamilyId(3), FamilyId(4), FamilyId(5)]);
}
