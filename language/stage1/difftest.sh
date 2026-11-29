#!/usr/bin/env bash
# The stage 1 lexer's differential test: every .lane file in the
# repository is lexed by stage 0's own lexer (stage0-tokens, which
# compiles language/stage0/src/lexer.rs unchanged) and by the stage 1
# lexer (tokens.lane), on the VM (`lane run`) and as a native executable
# (`lane build`); the three listings must be identical, byte for byte.
#
#   language/stage1/difftest.sh [--vm] [--native]
#
# With neither flag it runs both engines. LANE names the stage 0 `lane`
# to use; by default the release build in language/stage0/target. It
# builds stage0-tokens with cargo (one build, no parallel jobs), and
# exits 0 only if every file matches on every engine it ran, except the
# files listed in KNOWN below, which are reported but not counted.

set -u

here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)

# Inputs where stage 0 and stage 1 are known to differ, each with the
# finding that explains it: `["path/file.lane"]="LN-..."`. None today.
declare -A KNOWN=()

run_vm=0
run_native=0
for arg in "$@"; do
    case "$arg" in
        --vm) run_vm=1 ;;
        --native) run_native=1 ;;
        *) echo "usage: difftest.sh [--vm] [--native]" >&2; exit 64 ;;
    esac
done
if [ $run_vm -eq 0 ] && [ $run_native -eq 0 ]; then
    run_vm=1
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
    echo "difftest: no stage 0 'lane' found; set LANE" >&2
    exit 66
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

echo "building stage0-tokens"
cargo build --release --jobs 1 --quiet --manifest-path "$here/stage0-tokens/Cargo.toml" || exit 70
stage0="$here/stage0-tokens/target/release/stage0-tokens"
[ -x "$stage0.exe" ] && stage0="$stage0.exe"

native="$work/tokens"
case "$(uname -s)" in MINGW*|MSYS*|CYGWIN*) native="$work/tokens.exe" ;; esac
if [ $run_native -eq 1 ]; then
    echo "building tokens natively"
    (cd "$here" && "$lane" build tokens.lane -o "$native") >/dev/null || exit 70
fi

files=$(cd "$root" && find . -name '*.lane' -not -path './.claude/*' -not -path './.git/*' \
        -not -path '*/target/*' | sed 's|^\./||' | sort)

total=0
same=0
differ=0
known=0
for file in $files; do
    total=$((total + 1))
    "$stage0" "$root/$file" > "$work/stage0.txt" 2>&1
    bad=""
    if [ $run_vm -eq 1 ]; then
        (cd "$here" && "$lane" run tokens.lane -- "$root/$file") > "$work/vm.txt" 2>&1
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
        # The first engine that differs: `bad` is " vm", " native" or
        # " vm native".
        engine=${bad# }
        engine=${engine%% *}
        diff "$work/stage0.txt" "$work/$engine.txt" | head -8 | sed 's/^/    /'
    fi
done

echo "$same of $total files match stage 0 ($differ differ, $known known differences)"
[ $differ -eq 0 ]
