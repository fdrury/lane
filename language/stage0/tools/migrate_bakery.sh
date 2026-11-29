#!/bin/bash
# Migrate bakeries to blocks of `key: value` pairs (LN-520).
#
# Before the redesign a bakery only marked a project's root and held
# nothing but comments. This script keeps those comments and adds:
#   - a `project` block, named after the folder, pinning the Lane version
#     the project is built with (LN-523), read from stage 0's Cargo.toml;
#   - a `program` block for each program at the root whose main procedure follows
#     the coreutils convention, `procedure head__head_status(...)` in
#     `head.lane` (R45, LN-260, LN-527).
# A bakery that already holds a block is left alone, so running it twice
# changes nothing.
#
# Usage, from anywhere:
#   bash language/stage0/tools/migrate_bakery.sh [lane.bakery ...]
# With no arguments it migrates every `lane.bakery` under projects/.

set -eu
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../../.." && pwd)
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' "$here/../Cargo.toml" | head -n 1)

if [ $# -eq 0 ]; then
    set -- $(find "$repo/projects" -name lane.bakery | sort)
fi

for bakery in "$@"; do
    # Anything but comments and blank lines means it is migrated already.
    if grep -qv '^[[:space:]]*\(//.*\)\?$' "$bakery"; then
        echo "already migrated: $bakery"
        continue
    fi
    dir=$(cd "$(dirname "$bakery")" && pwd)
    name=$(basename "$dir" | tr '-' '_')
    {
        printf '\nproject %s {\n    lane: "%s",\n}\n' "$name" "$version"
        for file in "$dir"/*.lane; do
            [ -f "$file" ] || continue
            stem=$(basename "$file" .lane)
            if grep -q "^procedure ${stem}__${stem}_status(" "$file"; then
                printf '\nprogram %s {\n    main: %s__%s_status,\n}\n' "$stem" "$stem" "$stem"
            fi
        done
    } >> "$bakery"
    echo "migrated: $bakery"
done
