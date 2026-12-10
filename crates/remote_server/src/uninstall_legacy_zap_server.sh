#!/usr/bin/env bash
# Removes the SSH extension of the original Zap from this host: stops its daemons, then deletes
# its install directory. ZapNG's own extension, in another directory, is not touched.
#
# setup.rs fills in:
#   {legacy_dir}            - ~/.zap/remote-server
#   {legacy_binary_prefix}  - zap-oss
set -e

legacy_dir="{legacy_dir}"
case "$legacy_dir" in
  "~"|"~/"*) legacy_dir="${HOME}${legacy_dir#\~}" ;;
esac
[ -d "$legacy_dir" ] || exit 0

# A daemon writes its PID into <identity>/server[-<hash>].pid. Only a process that still runs a
# binary of that directory is stopped: a stale file may name a PID that now belongs to another.
for pid_file in "$legacy_dir"/*/server*.pid; do
  [ -f "$pid_file" ] || continue
  pid=$(cat "$pid_file" 2>/dev/null || true)
  case "$pid" in
    ''|*[!0-9]*) continue ;;
  esac
  case "$(ps -p "$pid" -o command= 2>/dev/null || true)" in
    *"${legacy_dir#"$HOME"}/{legacy_binary_prefix}"*) kill "$pid" 2>/dev/null || true ;;
  esac
done

rm -rf "$legacy_dir"
# The directory above it goes too when nothing else is in it: a Zap installed on this host
# itself keeps its own files there.
rmdir "$(dirname "$legacy_dir")" 2>/dev/null || true
