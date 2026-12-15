use super::*;

#[test]
fn cli_agent_pane_may_grow_past_a_third_of_the_terminal() {
    let max = cli_subagent_max_size(vec2f(1000., 600.));
    assert_eq!(
        max.x(),
        1000. * CLI_SUBAGENT_MAX_WIDTH_RATIO - CLI_SUBAGENT_HORIZONTAL_MARGIN
    );
    assert!(max.x() > 1000. * 0.3);
    assert_eq!(max.y(), 600. - CLI_SUBAGENT_VERTICAL_MARGIN * 3.);
}

#[test]
fn cli_agent_pane_limit_is_never_negative() {
    assert_eq!(cli_subagent_max_size(vec2f(4., 10.)), vec2f(0., 0.));
}
