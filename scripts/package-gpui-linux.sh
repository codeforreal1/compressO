#!/usr/bin/env bash
set -euo pipefail
exec bash "$(dirname "$0")/../gpui-app/scripts/package-gpui-linux.sh" "$@"
