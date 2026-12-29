#!/bin/bash
# Cloud sessions only: unpack CI's compiled release build. A failure never stops the session; cargo then compiles as usual.
[[ ${CLAUDE_CODE_REMOTE:-} == true ]] || exit 0
"${CLAUDE_PROJECT_DIR:-$(dirname "$0")/../..}/tools/build_cache.sh" fetch || echo "The published build was not unpacked; tools/build_cache.sh fetch retries."
exit 0
