#!/bin/sh
# Contract tests for install.sh's release choice. No network, nothing installed:
# only the newest_tag function is loaded and fed fixed GitHub API responses.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
sed -n '/^newest_tag()/,/^}/p' "$here/../install.sh" > "$tmp/newest_tag.sh"
. "$tmp/newest_tag.sh"

fail=0
check() { # name, expected, stable, json
    got=$(printf '%s\n' "$4" | newest_tag "$3")
    if [ "$got" != "$2" ]; then
        echo "FAIL: $1: expected '$2', got '$got'"
        fail=1
    fi
}

# The order GitHub returned on 2026-12-06: a re-published beta before 2.0.0.
api='[
  {
    "tag_name": "v2.0.0-beta.6",
    "draft": false,
    "prerelease": false
  },
  {
    "tag_name": "v2.0.0",
    "draft": false,
    "prerelease": false
  },
  {
    "tag_name": "v2.0.0-beta.7",
    "draft": false,
    "prerelease": true
  }
]'
check "stable beats an earlier-listed beta" v2.0.0 "" "$api"
check "stable beats an earlier-listed beta (--stable)" v2.0.0 true "$api"

compact='[{"tag_name":"v2.1.0-beta.9","draft":false,"prerelease":true},{"tag_name":"v2.1.0-rc.1","draft":false,"prerelease":true},{"tag_name":"v2.1.0-beta.10","draft":false,"prerelease":true},{"tag_name":"v2.0.9","draft":false,"prerelease":false},{"tag_name":"v2.0.10","draft":false,"prerelease":false},{"tag_name":"v3.0.0","draft":true,"prerelease":false},{"tag_name":"v1.9.9","draft":false,"prerelease":false},{"tag_name":"v9.9.9;x","draft":false,"prerelease":false}]'
check "rc beats beta, numbers compare as numbers" v2.1.0-rc.1 "" "$compact"
check "--stable skips pre-releases, drafts, 1.x and bad tags" v2.0.10 true "$compact"
check "nothing published" "" "" '[]'

[ "$fail" = 0 ] && echo "install.sh release choice: all tests passed"
exit "$fail"
