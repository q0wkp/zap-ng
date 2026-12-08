use super::*;

#[test]
fn format_credits_never_rounds_a_real_charge_to_zero() {
    crate::i18n::init(Some("en"));

    assert_eq!(format_credits(0.0), "0 credits");
    assert_eq!(format_credits(0.03), "<0.1 credits");
    assert_eq!(format_credits(0.1), "0.1 credits");
    assert_eq!(format_credits(1.0), "1 credit");
    assert_eq!(format_credits(2.5), "2.5 credits");
}
