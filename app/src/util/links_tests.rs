// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

#[test]
fn docs_link_names_the_page_of_the_language() {
    assert_eq!(
        DocsLink::WARPIFY.url_for_language(false),
        "https://github.com/q0wkp/zap-ng/blob/main/docs/warpify.md"
    );
    assert_eq!(
        DocsLink::WARPIFY_SSH.url_for_language(false),
        "https://github.com/q0wkp/zap-ng/blob/main/docs/warpify.md#ssh"
    );
    assert_eq!(
        DocsLink::WARPIFY_SSH.url_for_language(true),
        "https://github.com/q0wkp/zap-ng/blob/main/docs/zh_CN/warpify.md#ssh"
    );
    assert_eq!(
        DocsLink::INDEX.url_for_language(true),
        "https://github.com/q0wkp/zap-ng/blob/main/docs/README/README_CN.md"
    );
}

/// Every page and anchor the interface links to exists in both languages of the docs.
#[test]
fn docs_links_point_to_existing_pages_and_anchors() {
    let docs = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs");
    for link in DocsLink::ALL {
        for is_chinese in [false, true] {
            let path = docs.join(page_path(link.page, is_chinese));
            let text = std::fs::read_to_string(&path)
                .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
            if let Some(anchor) = link.anchor {
                assert!(
                    text.contains(&format!("<a id=\"{anchor}\"></a>")),
                    "{} has no anchor {anchor}",
                    path.display()
                );
            }
        }
    }
}
