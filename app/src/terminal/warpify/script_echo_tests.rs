// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::rows_to_remove;

/// What is left of `screen` once the rows found are taken off it.
fn left(screen: &str) -> Vec<&str> {
    let rows: Vec<&str> = screen.lines().collect();
    let removed = rows_to_remove(rows.iter().copied());
    let is_left = |index: &usize| !removed.iter().any(|range| range.contains(index));
    (0..rows.len())
        .filter(is_left)
        .map(|index| rows[index])
        .collect()
}

#[test]
fn a_script_goes_with_its_prompt_and_the_blank_rows_at_the_top() {
    // The line breaks inside a word of its beginning, and at a blank.
    let screen = r#"

last login: today
~ % ls
notes.txt
~ %  if [ -z "$WARP_BOOT
STRAPPED" ]; then eval 'export WARP_HONOR_PS1=0;
 unsetopt ZLE'; else eval '_hostname=x;warp_bootstrap
ped'; fi
"#;
    assert_eq!(left(screen), ["last login: today", "~ % ls", "notes.txt"]);
}

#[test]
fn the_body_goes_with_the_first_line_and_what_the_user_did_after_it_stays() {
    let zsh = r#"P>  if [ -z "$WARP_BOOTSTRAPPED" ]; then eval 'export WARP_HONOR_PS1=0; x'; else eval 'warp_bootstrapped'; fi
P>  setopt interactivecomments
 read -r -d '' WARP_BOOTSTRAP_VAR << 'EOM'; eval "$WARP_BOOTSTRAP_VAR"; unset WARP_BOOTSTRAP_VAR
if [[ -z $WARP_BOOTSTRAPPED ]]; then
fi
EOM
cat <<EOM > notes
one
EOM
 if [ -z "$WARP_BOOTSTRAPPED" ]; then eval 'export WARP_HONOR_PS1=0; x'; else eval 'warp_bootstrapped'; fi
cat <<EOM
two
EOM
two"#;
    assert_eq!(
        left(zsh),
        [
            "cat <<EOM > notes",
            "one",
            "EOM",
            "cat <<EOM",
            "two",
            "EOM",
            "two"
        ]
    );

    let bash = r#"$ make
$  if [ -z "$WARP_BOOTSTRAPPED" ]; then eval 'export WARP_HONOR_PS1=1; x'; else eval 'warp_bootstrapped'; fi
$  HISTCONTROL=ignorespace
$  read -r -d '' WARP_BOOTSTRAP_VAR << 'EOM'
> warp_bootstrapped
> EOM
$  stty sane
$  eval "$WARP_BOOTSTRAP_VAR"; unset WARP_BOOTSTRAP_VAR
make test"#;
    assert_eq!(left(bash), ["$ make", "make test"]);

    let fish = r#"~>  if test -z "$WARP_BOOTSTRAPPED"; eval 'export WARP_HONOR_PS1=0; x'; else; eval 'warp_bootstrapped'; end
~>  begin
set -g fish_private_mode $saved_fish_private_mode
begin
set -g fish_private_mode $saved_fish_private_mode
end
ls"#;
    assert_eq!(left(fish), ["ls"]);

    let sourced = r#"~>  if test -z "$WARP_BOOTSTRAPPED"; eval 'export WARP_HONOR_PS1=0; x'; else; eval 'warp_bootstrapped'; end
~>  source '/tmp/.tmpAbC123'
ls"#;
    assert_eq!(left(sourced), ["ls"]);
}

#[test]
fn the_blank_rows_above_a_script_go_with_it() {
    let screen = r#"session "build" created



~ %  if [ -z "$WARP_BOOTSTRAPPED" ]; then eval 'export WARP_HONOR_PS1=0; x'; else eval 'warp_bootstrapped'; fi
make

done"#;
    assert_eq!(
        left(screen),
        [r#"session "build" created"#, "make", "", "done"]
    );
}

#[test]
fn what_only_looks_like_a_script_stays() {
    // One cut off, and one quoted without its command.
    let screen = r#"~ %  if [ -z "$WARP_BOOTSTRAPPED" ]; then eval 'export WARP_HONOR_PS1=0;
~ % echo "$WARP_BOOTSTRAPPED"
1"#;
    assert_eq!(left(screen).len(), 3);
    assert!(rows_to_remove([]).is_empty());
}
