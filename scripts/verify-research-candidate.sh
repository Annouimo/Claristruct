#!/bin/sh
# Run from a trusted job with a previously verified Claristruct binary and both
# exact commit objects locally available. Do not execute candidate scripts.
set -eu
if [ "$#" -ne 4 ]; then
    echo 'Usage: verify-research-candidate.sh BINARY WORKSPACE TRUSTED_BASE CANDIDATE' >&2
    exit 64
fi
binary=$1
workspace=$2
trusted=$3
candidate=$4
"$binary" check --project "$workspace" --target "$candidate" --gate-base "$trusted"
