#!/usr/bin/env bash
# Remembers when each /repo-health job last ran in this repo, and says what a loop should do next.
set -euo pipefail
jobs=(full web review mutants errors deps bench hotspots functions recurring docs)
log="$(git rev-parse --show-toplevel)/plan/repo-health.tsv"
improvements_per_job=4
improvements_per_review=16
known() { for j in "${jobs[@]}" improve; do [ "$j" = "$1" ] && return 0; done; return 1; }
case "${1:-}" in
  turn)
    [ -f "$log" ] || { echo improve; exit; }
    newest=$(awk -F'\t' 'END { print $2 }' "$log")
    since=$(awk -F'\t' '$2 == "improve" { n++; next } { n = 0 } END { print n + 0 }' "$log")
    unreviewed=$(awk -F'\t' '$2 == "review" { n = 0 } $2 == "improve" { n++ } END { print n + 0 }' "$log")
    last=$(awk -F'\t' '$2 != "improve" && $2 != "web" { j = $2 } END { print j }' "$log")
    if [ "$newest" = full ]; then echo web
    elif [ "$since" -lt "$improvements_per_job" ]; then echo improve
    elif [ "$unreviewed" -ge "$improvements_per_review" ]; then echo review
    elif [ "$last" != full ]; then echo full
    else "$0" next; fi ;;
  next)
    best=""; best_line=""
    for j in "${jobs[@]}"; do
      line=0
      [ -f "$log" ] && line=$(awk -F'\t' -v j="$j" '$2 == j { n = NR } END { print n + 0 }' "$log")
      if [ -z "$best" ] || [ "$line" -lt "$best_line" ]; then best=$j; best_line=$line; fi
    done
    echo "$best" ;;
  done)
    known "${2:-}" || { echo "unknown job '${2:-}', expected one of: ${jobs[*]}" >&2; exit 1; }
    mkdir -p "$(dirname "$log")"
    printf '%s\t%s\t%s\n' "$(date +%F)" "$2" "$(printf '%s' "${3:-}" | tr '\t\n' '  ')" >> "$log" ;;
  log) [ -f "$log" ] && cat "$log" || true ;;
  *) echo "usage: job.sh next | turn | done <job> [result] | log" >&2; exit 1 ;;
esac
