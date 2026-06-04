#!/usr/bin/env bash
#
# Print the CHANGELOG.md section body for one version, with the "## [x] - date"
# header and surrounding blank lines stripped. The release workflow feeds the
# output to the GitHub Release body.
#
#   scripts/extract-changelog.sh 0.2.0 [path/to/CHANGELOG.md]
#
# Exits non-zero with no output if the version has no section.
set -euo pipefail

ver="${1:?usage: extract-changelog.sh <version> [changelog]}"
file="${2:-CHANGELOG.md}"

[ -r "$file" ] || { echo "changelog not found: $file" >&2; exit 1; }

# Print lines after "## [<ver>]" up to (but not including) the next "## [".
section="$(awk -v ver="$ver" '
  $0 ~ "^## \\[" ver "\\]" { grab=1; next }
  grab && /^## \[/         { exit }
  grab                     { print }
' "$file")"

# Trim leading and trailing blank lines.
section="$(printf '%s\n' "$section" | sed -e '/./,$!d' | sed -e ':a' -e '/^\s*$/{$d;N;ba}')"

if [ -z "$section" ]; then
  echo "no changelog section for version $ver" >&2
  exit 1
fi

printf '%s\n' "$section"
