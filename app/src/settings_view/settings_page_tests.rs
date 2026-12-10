// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use pathfinder_geometry::vector::vec2f;
use warpui::platform::WindowStyle;
use warpui::{App, Entity, Presenter, TypedActionView, View, WindowInvalidation};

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
        // Initialize in English first: `init` is once per process, and this test must not decide
        // the locale for every other test when it happens to run first. Then switch to Chinese
        // for this test only, holding the locale lock until it is back in English.
        crate::i18n::init(Some("en"));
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

/// A no-observable-output trailing-element closure, for testing attachment and visibility only.
fn stub_trailing_element(_: &TestPage, _: &Appearance, _: &AppContext) -> Box<dyn Element> {
    Empty::new().finish()
}

/// A page widget with fixed search terms, for testing page filtering only.
struct StubWidget {
    terms: &'static str,
}

impl SettingsWidget for StubWidget {
    type View = TestPage;

    fn search_terms(&self) -> &str {
        self.terms
    }

    fn render(&self, _: &Self::View, _: &Appearance, _: &AppContext) -> Box<dyn Element> {
        Empty::new().finish()
    }
}

/// An Uncategorized page with one widget plus a title trailing element.
fn uncategorized_page_with_title_trailing_element() -> PageType<TestPage> {
    let widgets: Vec<Box<dyn SettingsWidget<View = TestPage>>> = vec![Box::new(StubWidget {
        terms: "unrelated child setting",
    })];
    PageType::new_uncategorized(
        widgets,
        Some(PageTitle::new("Page").with_trailing_element(stub_trailing_element)),
    )
}

#[test]
fn title_trailing_element_is_present_regardless_of_widget_filter() {
    // The title trailing element takes no part in search: it must be present whether or not any
    // body widget matches, and must never affect MatchData.
    App::test((), |mut app| async move {
        app.update(|ctx| {
            let mut page = uncategorized_page_with_title_trailing_element();
            let match_data = page.update_filter("totally unrelated query", ctx);
            assert!(!match_data.is_truthy());

            let FilteredPageType::Uncategorized { widgets, title, .. } = page.get_filtered() else {
                panic!("expected Uncategorized page");
            };
            assert!(widgets.is_empty());
            assert!(title.is_some_and(|t| t.trailing_element.is_some()));
        });
    });
}

/// A Categorized page with one category holding two child widgets and a trailing element.
fn categorized_page_with_trailing() -> PageType<TestPage> {
    let children: Vec<Box<dyn SettingsWidget<View = TestPage>>> = vec![
        Box::new(StubWidget {
            terms: "child one settings",
        }),
        Box::new(StubWidget {
            terms: "child two settings",
        }),
    ];
    let category = Category::with_header(
        CategoryHeader::new("Master").with_trailing_element(stub_trailing_element),
        children,
    );
    PageType::new_categorized(vec![category], None)
}

/// The number of widgets and whether the trailing element is present for the sole category of a
/// `categorized_page_with_trailing`-shaped page.
fn categorized_widget_and_trailing_state<V: View>(page: &PageType<V>) -> Vec<(usize, bool)> {
    let FilteredPageType::Categorized { categories, .. } = page.get_filtered() else {
        panic!("expected Categorized page");
    };
    categories
        .into_iter()
        .map(|c| (c.widgets.len(), c.trailing_element.is_some()))
        .collect()
}

#[test]
fn category_trailing_element_renders_alongside_a_matching_child() {
    App::test((), |mut app| async move {
        app.update(|ctx| {
            let mut page = categorized_page_with_trailing();
            let match_data = page.update_filter("child one", ctx);
            assert!(match_data.is_truthy());
            assert_eq!(
                categorized_widget_and_trailing_state(&page),
                vec![(1, true)]
            );
        });
    });
}

#[test]
fn category_and_its_trailing_element_are_dropped_when_no_child_matches() {
    // The trailing element takes no part in search, so visibility is decided purely by the
    // children: a query can't resurface the category through the accessory.
    App::test((), |mut app| async move {
        app.update(|ctx| {
            let mut page = categorized_page_with_trailing();
            let match_data = page.update_filter("totally unrelated query", ctx);
            assert!(!match_data.is_truthy());
            assert_eq!(categorized_widget_and_trailing_state(&page), vec![]);
        });
    });
}

#[test]
fn category_with_trailing_element_shows_everything_on_empty_query() {
    App::test((), |mut app| async move {
        app.update(|ctx| {
            let mut page = categorized_page_with_trailing();
            let match_data = page.update_filter("", ctx);
            assert!(match_data.is_truthy());
            assert_eq!(
                categorized_widget_and_trailing_state(&page),
                vec![(2, true)]
            );
        });
    });
}

/// Renders a `categorized_page_with_trailing` page, whose category has no subtitle (a
/// `render_sub_header` header, not `render_sub_header_with_description`).
struct CategoryHeaderTrailingElementTestView;

impl Entity for CategoryHeaderTrailingElementTestView {
    type Event = ();
}

impl View for CategoryHeaderTrailingElementTestView {
    fn ui_name() -> &'static str {
        "CategoryHeaderTrailingElementTestView"
    }

    fn render(&self, app: &AppContext) -> Box<dyn Element> {
        categorized_page_with_trailing().render(&TestPage, app)
    }
}

impl TypedActionView for CategoryHeaderTrailingElementTestView {
    type Action = ();
}

/// Regression test: a category header with a trailing element and no subtitle used to panic flex
/// layout (see `render_header_with_trailing_element`'s `Shrinkable` fix).
#[test]
fn category_header_with_trailing_element_and_no_subtitle_does_not_panic_flex_layout() {
    App::test((), |mut app| async move {
        let app = &mut app;
        app.add_singleton_model(|_| Appearance::mock());

        let (window_id, _view) = app.add_window(WindowStyle::NotStealFocus, |_| {
            CategoryHeaderTrailingElementTestView
        });
        let root_view_id = app
            .root_view_id(window_id)
            .expect("window should have a root view");

        let mut presenter = Presenter::new(window_id);
        let invalidation = WindowInvalidation {
            updated: [root_view_id].into_iter().collect(),
            ..Default::default()
        };

        app.update(move |ctx| {
            presenter.invalidate(invalidation, ctx);
            // Panicked here before the fix.
            presenter.build_scene(vec2f(800., 600.), 1., None, ctx);
        });
    });
}
