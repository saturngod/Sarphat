#!/usr/bin/env bash
# Run a command; on failure, post its error lines as a workflow annotation so
# the cause is readable through the public API (job logs need a sign-in).
#   annotate.sh <title> <command...>
title="$1"; shift
log="$(mktemp)"
"$@" 2>&1 | tee "$log"
status=${PIPESTATUS[0]}
if [ "$status" -ne 0 ]; then
  body="$( (grep -nE -A6 "^(error|warning)(\[|:)|panicked|FAILED|failures:|assert" "$log" || tail -n 60 "$log") | head -n 120 | tail -c 3800)"
  body="${body//'%'/'%25'}"; body="${body//$'\r'/}"; body="${body//$'\n'/'%0A'}"
  echo "::error title=${title}::${body}"
fi
exit "$status"
