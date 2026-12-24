# SPDX-FileCopyrightText: 2026 q0wkp
# SPDX-License-Identifier: AGPL-3.0-only
#
# Joins a bash that was bootstrapped before, as a subshell of a new terminal session: a shell in a
# zmx session that a terminal attaches to again. Only the session ID changes: the InitShell hook is
# sent anew, saying that the shell needs no bootstrap script, and the shell reports itself
# bootstrapped at once.
# What the init script for a fresh subshell changes (the terminal mode, PROMPT_COMMAND) is left
# as the earlier bootstrap set it.
WARP_SESSION_ID=@@WARP_SESSION_ID@@
_hostname=$(command -pv hostname >/dev/null 2>&1 && command -p hostname 2>/dev/null || command -p uname -n)
_user=$(command -pv whoami >/dev/null 2>&1 && command -p whoami 2>/dev/null || echo $USER)
_msg=$(printf "{\"hook\": \"InitShell\", \"value\": {\"session_id\": $WARP_SESSION_ID, \"shell\": \"bash\", \"user\": \"%s\", \"hostname\": \"%s\", \"is_subshell\": true, \"is_bootstrapped\": true}}" "$_user" "$_hostname" | command -p od -An -v -tx1 | command -p tr -d " \n")
printf '\x1b\x50\x24\x64%s\x1b\x5c' "$_msg"
unset _hostname _user _msg
warp_bootstrapped
