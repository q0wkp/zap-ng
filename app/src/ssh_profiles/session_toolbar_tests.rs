// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

#[test]
fn a_forward_is_shown_by_where_it_listens_and_leads() {
    crate::i18n::init(Some("en"));
    let mut forward = ForwardedPort::default();
    assert_eq!(
        forward_route(&forward),
        "127.0.0.1:8000 \u{2192} 127.0.0.1:80"
    );
    forward.kind = ForwardType::Dynamic;
    assert_eq!(
        forward_route(&forward),
        "127.0.0.1:8000 \u{2192} SOCKS proxy"
    );
}

#[test]
fn each_field_of_the_form_reads_and_writes_its_own_text() {
    let mut fields = ForwardFields::default();
    for (index, field) in PORT_FIELDS.into_iter().enumerate() {
        set_field_text(&mut fields, field, format!("value {index}"));
    }
    for (index, field) in PORT_FIELDS.into_iter().enumerate() {
        assert_eq!(field_text(&fields, field), format!("value {index}"));
    }
}

#[test]
fn the_types_carry_tabbys_names() {
    crate::i18n::init(Some("en"));
    assert_eq!(kind_label(ForwardType::Local), "Local");
    assert_eq!(kind_label(ForwardType::Remote), "Remote");
    assert_eq!(kind_label(ForwardType::Dynamic), "Dynamic");
}
