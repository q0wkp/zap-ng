use super::zap_ng_fallback_fonts::fonts_to_offer;

#[test]
fn the_add_dropdown_offers_the_fonts_not_yet_listed_sorted() {
    let installed = ["Songti SC", "Hack", "Menlo", "Courier New"].map(str::to_owned);
    let listed = ["Menlo".to_owned()];
    assert_eq!(
        fonts_to_offer(&installed, &listed),
        ["Courier New", "Hack", "Songti SC"].map(str::to_owned)
    );
}
