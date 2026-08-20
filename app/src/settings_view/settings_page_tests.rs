// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use warpui::{App, Entity, View};

use super::*;

struct TestPage;

impl Entity for TestPage {
    type Event = ();
}

impl View for TestPage {
    fn ui_name() -> &'static str {
        "SettingsSearchTestPage"
    }

    fn render(&self, _app: &AppContext) -> Box<dyn Element> {
        Empty::new().finish()
    }
}

/// A setting whose label is the translation of `label_key` (rendered through `t!`, as the
/// real pages do), and whose English search terms are `terms`.
struct TestWidget {
    terms: &'static str,
    label: fn() -> String,
}

impl SettingsWidget for TestWidget {
    type View = TestPage;

    fn search_terms(&self) -> &str {
        self.terms
    }

    fn render(&self, _: &TestPage, appearance: &Appearance, _: &AppContext) -> Box<dyn Element> {
        Text::new(
            (self.label)(),
            appearance.ui_font_family(),
            appearance.ui_font_size(),
        )
        .finish()
    }
}

/// Copy on select, line height and window background (whose label says nothing of 背景).
fn test_page() -> PageType<TestPage> {
    PageType::new_uncategorized(
        vec![
            Box::new(TestWidget {
                terms: "copy on select",
                label: || crate::t!("toggle-suffix-copy-on-select"),
            }),
            Box::new(TestWidget {
                terms: "text terminal font line height",
                label: || crate::t!("settings-appearance-font-line-height-label"),
            }),
            Box::new(TestWidget {
                terms: "sync with os theme themes background backgrounds",
                label: || crate::t!("settings-appearance-category-themes"),
            }),
        ],
        None,
    )
}

fn search(
    page: &mut PageType<TestPage>,
    page_name: &str,
    query: &str,
    app: &AppContext,
) -> Vec<usize> {
    page.index_shown_text(&TestPage, page_name, query, app);
    page.update_filter(query, app);
    match page {
        PageType::Uncategorized { filter, .. } => filter.clone(),
        _ => unreachable!("the test page has no categories"),
    }
}

#[test]
fn synonyms_map_words_and_their_beginnings_to_english_terms() {
    let synonyms =
        SearchSynonyms::parse("背景: background; 键位：Keybindings shortcuts；broken; :x");
    assert_eq!(
        synonyms.english_terms("背景").collect::<Vec<_>>(),
        ["background"]
    );
    assert_eq!(
        synonyms.english_terms("背").collect::<Vec<_>>(),
        ["background"]
    );
    assert_eq!(
        synonyms.english_terms("键位").collect::<Vec<_>>(),
        ["keybindings", "shortcuts"]
    );
    assert_eq!(synonyms.english_terms("复制").count(), 0);
}

#[test]
fn chinese_queries_find_settings_by_their_shown_names() {
    App::test((), |app| async move {
        crate::i18n::init(Some("zh-CN"));
        // Tests share the process-wide loader when not run one per process: switch it to
        // Chinese for this test only, and back to English at the end.
        crate::i18n::set_locale("zh-CN");
        app.add_singleton_model(|_| Appearance::mock());
        app.read(|ctx| {
            let mut page = test_page();
            // By the translated label, without word boundaries.
            assert_eq!(search(&mut page, "外观", "复制", ctx), [0]);
            assert_eq!(search(&mut page, "外观", "选中即复制", ctx), [0]);
            // The index lasts for the search; clearing the query drops it.
            assert_eq!(search(&mut page, "外观", "", ctx), [0, 1, 2]);
            assert_eq!(search(&mut page, "外观", "行高", ctx), [1]);
            // By a synonym the labels do not contain, also while it is being typed.
            assert_eq!(search(&mut page, "外观", "", ctx), [0, 1, 2]);
            assert_eq!(search(&mut page, "外观", "背景", ctx), [2]);
            assert_eq!(search(&mut page, "外观", "", ctx), [0, 1, 2]);
            assert_eq!(search(&mut page, "外观", "背", ctx), [2]);
            // By the page's name, and mixed with English search terms.
            assert_eq!(search(&mut page, "外观", "", ctx), [0, 1, 2]);
            assert_eq!(search(&mut page, "外观", "外观", ctx), [0, 1, 2]);
            assert_eq!(search(&mut page, "外观", "", ctx), [0, 1, 2]);
            assert_eq!(search(&mut page, "外观", "复制 select", ctx), [0]);
            assert_eq!(search(&mut page, "外观", "", ctx), [0, 1, 2]);
            assert!(search(&mut page, "外观", "代理", ctx).is_empty());
        });
        crate::i18n::set_locale("en");
    });
}

#[test]
fn english_search_keeps_to_the_search_terms() {
    App::test((), |app| async move {
        crate::i18n::init(Some("en"));
        app.add_singleton_model(|_| Appearance::mock());
        app.read(|ctx| {
            let mut page = test_page();
            assert_eq!(search(&mut page, "Appearance", "copy", ctx), [0]);
            assert_eq!(search(&mut page, "Appearance", "line height", ctx), [1]);
            // Neither the shown text nor the page name is searched in English.
            assert!(search(&mut page, "Appearance", "Appearance", ctx).is_empty());
            assert!(search(&mut page, "Appearance", "复制", ctx).is_empty());
        });
    });
}

use super::{Category, FilteredPageType, categories_with_visible_content};

struct NeverRendersWidget {
    terms: &'static str,
}

impl SettingsWidget for NeverRendersWidget {
    type View = TestPage;

    fn search_terms(&self) -> &str {
        self.terms
    }

    fn should_render(&self, _: &AppContext) -> bool {
        false
    }

    fn render(&self, _: &Self::View, _: &Appearance, _: &AppContext) -> Box<dyn Element> {
        Empty::new().finish()
    }
}

#[test]
fn category_whose_sole_widget_cannot_render_has_no_visible_content_before_any_filter_pass() {
    App::test((), |mut app| async move {
        app.update(|ctx| {
            let children: Vec<Box<dyn SettingsWidget<View = TestPage>>> =
                vec![Box::new(NeverRendersWidget {
                    terms: "cloud handoff",
                })];
            let page =
                PageType::new_categorized(vec![Category::new("Cloud Handoff", children)], None);

            let FilteredPageType::Categorized { categories, .. } = page.get_filtered() else {
                panic!("expected Categorized page");
            };
            assert_eq!(
                categories.len(),
                1,
                "the untouched filter includes every widget index, so the category is still present here"
            );
            assert!(
                categories_with_visible_content(categories, ctx).is_empty(),
                "the category's sole widget can't render right now, so it has nothing visible to show"
            );
        });
    });
}

#[test]
fn category_whose_sole_widget_cannot_render_has_no_visible_content_after_an_empty_query() {
    App::test((), |mut app| async move {
        app.update(|ctx| {
            let children: Vec<Box<dyn SettingsWidget<View = TestPage>>> =
                vec![Box::new(NeverRendersWidget {
                    terms: "cloud handoff",
                })];
            let mut page =
                PageType::new_categorized(vec![Category::new("Cloud Handoff", children)], None);
            page.update_filter("", ctx);

            let FilteredPageType::Categorized { categories, .. } = page.get_filtered() else {
                panic!("expected Categorized page");
            };
            assert!(
                categories.is_empty(),
                "an empty-query filter pass already drops a category with no should_render widgets"
            );
        });
    });
}
