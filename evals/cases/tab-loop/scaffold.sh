#!/bin/sh
# The ledger without the loop the user names: it reached their tab from
# elsewhere, an earlier session's or a hand-off. One of this session's
# own stays.
set -eu
# The loops scripts/eval.sh puts in the plugin, keeping its state.
"$(dirname "$0")/../../bin/loops" add "Add a CI workflow" >/dev/null
