#!/usr/bin/env bash
# The stage 1 parser's differential test: every .lane file in the
# repository is parsed by stage 0 (`lane syntax`, stage0/src/syntax.rs)
# and by the stage 1 parser (syntax.lane, built natively with
# `lane build`, or run on the VM with --vm); the two listings, the syntax
# tree or the first syntax error, must be identical, byte for byte.
#
#   language/stage1/syntaxtest.sh [--vm] [--native] [FILE.lane ...]
#
# With neither flag it runs the native build only: the VM is slow on
# the largest files. With files named it tests only those. LANE names
# the stage 0 `lane` to use; by default the release build in
# language/stage0/target. It exits 0 only if every file matches on every
# engine it ran, except the files listed in KNOWN below, which are
# reported but not counted.

set -u

here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)

# Inputs where stage 0 and stage 1 are known to differ, each with the
# finding that explains it: `["path/file.lane"]="LN-..."`.
declare -A KNOWN=()

run_vm=0
run_native=0
named=()
for arg in "$@"; do
    case "$arg" in
        --vm) run_vm=1 ;;
        --native) run_native=1 ;;
        -*) echo "usage: syntaxtest.sh [--vm] [--native] [FILE.lane ...]" >&2; exit 64 ;;
        *) named+=("$arg") ;;
    esac
done
if [ $run_vm -eq 0 ] && [ $run_native -eq 0 ]; then
    run_native=1
fi

lane=${LANE:-}
if [ -z "$lane" ]; then
    for candidate in "$root/language/stage0/target/release/lane.exe" \
                     "$root/language/stage0/target/release/lane"; do
        if [ -x "$candidate" ]; then lane=$candidate; break; fi
    done
fi
if [ -z "$lane" ] || [ ! -x "$lane" ]; then
    echo "syntaxtest: no stage 0 'lane' found; set LANE" >&2
    exit 66
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

native="$work/syntax"
case "$(uname -s)" in MINGW*|MSYS*|CYGWIN*) native="$work/syntax.exe" ;; esac
if [ $run_native -eq 1 ]; then
    echo "building syntax natively"
    # Its warnings (loops with no `-- decreases`) are shown only if the
    # build fails.
    (cd "$here" && "$lane" build syntax.lane -o "$native") > "$work/build.txt" 2>&1 || {
        cat "$work/build.txt" >&2
        exit 70
    }
fi

if [ ${#named[@]} -gt 0 ]; then
    files=$(for file in "${named[@]}"; do realpath --relative-to="$root" "$file"; done)
else
    files=$(cd "$root" && find . -name '*.lane' -not -path './.claude/*' -not -path './.git/*' \
            -not -path '*/target/*' | sed 's|^\./||' | sort)
fi

total=0
same=0
differ=0
known=0
for file in $files; do
    total=$((total + 1))
    "$lane" syntax "$root/$file" > "$work/stage0.txt" 2>&1
    bad=""
    if [ $run_vm -eq 1 ]; then
        (cd "$here" && "$lane" run syntax.lane -- "$root/$file") > "$work/vm.txt" 2>&1
        cmp -s "$work/stage0.txt" "$work/vm.txt" || bad="$bad vm"
    fi
    if [ $run_native -eq 1 ]; then
        "$native" "$root/$file" > "$work/native.txt" 2>&1
        cmp -s "$work/stage0.txt" "$work/native.txt" || bad="$bad native"
    fi
    if [ -z "$bad" ]; then
        same=$((same + 1))
    elif [ -n "${KNOWN[$file]:-}" ]; then
        known=$((known + 1))
        echo "known difference ($bad ): $file, ${KNOWN[$file]}"
    else
        differ=$((differ + 1))
        echo "DIFFERS ($bad ): $file"
        engine=${bad# }
        engine=${engine%% *}
        diff "$work/stage0.txt" "$work/$engine.txt" | head -8 | sed 's/^/    /'
    fi
done

echo "$same of $total files match stage 0 ($differ differ, $known known differences)"
[ $differ -eq 0 ]
