#!/bin/sh
# Copyright (c) 2025 BoxTheta
#
# SPDX-License-Identifier: Apache-2.0

# Prints the release notes of a version: its section of CHANGELOG.md,
# without the heading. The release workflow publishes them on GitHub and
# on Warehouse.
#
#   .github/release-notes.sh 1.2.3 > notes.md

set -eu

awk -v heading="## [$1]" '
  index($0, heading) == 1 { found = 1; next }
  found && /^## \[/ { exit }
  found { print }
' CHANGELOG.md
