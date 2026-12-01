#!/bin/bash
# Kept for old callers: tools/fetch_bakes.sh now fetches only the neutral bake.
exec "$(dirname "$0")/fetch_bakes.sh"
