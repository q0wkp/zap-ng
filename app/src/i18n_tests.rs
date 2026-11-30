// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

#[test]
fn init_is_idempotent() {
    init(Some("en"));
    init(Some("en"));
    assert!(loader().is_some());
}

#[test]
fn fallback_chain_works() {
    // A loader of its own: the global one is shared by every test of the process, and most of them
    // need it in English.
    let loader = fluent_language_loader!();
    loader.load_fallback_language(&Localizations).unwrap();
    let requested = vec!["zh-CN".parse::<LanguageIdentifier>().unwrap()];
    i18n_embed::select(&loader, &Localizations, &requested).unwrap();
    // common-ok 中文已译
    assert_eq!(loader.get("common-ok"), "确定");
    // 不存在的 key — fluent 会返回 key 本身或带 marker 的字符串
    let missing = loader.get("definitely-does-not-exist");
    assert!(missing.contains("definitely-does-not-exist"));
}

#[test]
fn requested_languages_keep_preferred_order() {
    let languages = ["ja", "zh-CN"]
        .into_iter()
        .filter_map(parse_language_identifier)
        .collect();

    let languages = languages_or_fallback(languages);

    assert_eq!(languages[0].to_string(), "ja");
    assert_eq!(languages[1].to_string(), "zh-CN");
}

#[test]
fn requested_languages_fall_back_to_english_when_empty() {
    let languages = languages_or_fallback(Vec::new());

    assert_eq!(languages.len(), 1);
    assert_eq!(languages[0].to_string(), "en");
}
