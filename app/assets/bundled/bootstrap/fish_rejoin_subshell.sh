# SPDX-FileCopyrightText: 2026 q0wkp
# SPDX-License-Identifier: AGPL-3.0-only
#
# Joins a fish that was bootstrapped before, as a subshell of a new terminal session: a shell in a
# zmx session that a terminal attaches to again. Only the session ID changes: the InitShell hook is
# sent anew, saying that the shell needs no bootstrap script, and the shell reports itself
# bootstrapped at once.
set -g WARP_SESSION_ID @@WARP_SESSION_ID@@
set _hostname (command -v hostname >/dev/null 2>&1 && command hostname 2>/dev/null || uname -n)
set _user (command -v whoami >/dev/null 2>&1 && command whoami 2>/dev/null || echo $USER)
set _msg (printf "{\"hook\": \"InitShell\", \"value\": {\"session_id\": $WARP_SESSION_ID, \"user\": \"%s\", \"hostname\": \"%s\", \"shell\": \"fish\", \"is_subshell\": true, \"is_bootstrapped\": true}}" "$_user" "$_hostname" | command od -An -v -tx1 | command tr -d " \n")
printf '\x1b\x50\x24\x64%s\x1b\x5c' "$_msg"
set -e _hostname _user _msg
warp_bootstrapped
