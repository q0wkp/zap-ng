// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

#[test]
fn test_parse_6char() {
    let c = coloru_from_hex_alpha("#3994BC").unwrap();
    assert_eq!(c.r, 0x39);
    assert_eq!(c.g, 0x94);
    assert_eq!(c.b, 0xBC);
    assert_eq!(c.a, 255);
}

#[test]
fn test_parse_8char() {
    let c = coloru_from_hex_alpha("#3994BCB3").unwrap();
    assert_eq!(c.r, 0x39);
    assert_eq!(c.g, 0x94);
    assert_eq!(c.b, 0xBC);
    assert_eq!(c.a, 0xB3);
}

#[test]
fn test_parse_3char() {
    let c = coloru_from_hex_alpha("#ABC").unwrap();
    assert_eq!(c.r, 0xAA);
    assert_eq!(c.g, 0xBB);
    assert_eq!(c.b, 0xCC);
    assert_eq!(c.a, 255);
}

#[test]
fn test_serialize_opaque() {
    let c = ColorU {
        r: 0x39,
        g: 0x94,
        b: 0xBC,
        a: 255,
    };
    assert_eq!(coloru_to_hex_alpha_string(&c), "#3994bc");
}

#[test]
fn test_serialize_with_alpha() {
    let c = ColorU {
        r: 0x39,
        g: 0x94,
        b: 0xBC,
        a: 0xB3,
    };
    assert_eq!(coloru_to_hex_alpha_string(&c), "#3994bcb3");
}
