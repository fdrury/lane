#!/usr/bin/env bash
# Regenerate the four published GitHub repositories from this monorepo.
#
# The monorepo is the single source of truth. Each published repository is
# a mirror made from it with its history, by `git filter-repo` on a fresh
# clone:
#
#   lane                  public   everything but the three projects below
#   lane-coreutils        public   projects/coreutils, moved to the root
#   lane-examples         public   projects/examples, moved to the root
#   lane-advent-of-code   private  projects/advent-of-code, moved to the root
#
# The rewrite is deterministic: the same monorepo history gives the same
# mirror commits, so a later run gives a mirror whose `main` fast-forwards
# from what was pushed before. This script never force-pushes; if a push is
# refused as a non-fast-forward, someone rewrote the monorepo's history or
# pushed to a mirror directly, and a person must decide what to do.
#
# Usage (Git Bash on Windows, or any bash):
#
#   tools/publish.sh [options] [repo...]
#
#   repo...         only these mirrors (default: all four)
#   --branch REF    the monorepo branch to publish (default: main); the
#                   mirror's branch is always `main`
#   --workdir DIR   where the mirrors are made (default: $TMPDIR/lane-publish);
#                   each run replaces the mirror folders in it
#   --test          also build and test: `cargo test --no-fail-fast` in the `lane`
#                   mirror, then `lane check` of each project mirror's
#                   programs with that compiler
#   --push          push each mirror's `main` to github.com/fdrury/<repo>
#                   (without it, the script only prints what it would push)
#
# It needs git and git-filter-repo. If git-filter-repo is missing, it is
# installed with `python -m pip install --user git-filter-repo` (and the
# script says so). Pushing checks each GitHub repository's visibility
# first with the `gh` CLI when it is installed, and refuses to push the
# private Advent of Code mirror to a public repository.

set -euo pipefail

OWNER=fdrury
REPOS=(lane lane-coreutils lane-examples lane-advent-of-code)

usage() {
    sed -n '2,/^$/{s/^# \{0,1\}//;p}' "$0" | sed -n '/^Usage/,$p'
    exit "${1:-0}"
}

branch=main
workdir="${TMPDIR:-/tmp}/lane-publish"
push=0
run_tests=0
only=()
while [ $# -gt 0 ]; do
    case "$1" in
        --branch) branch=${2:?--branch needs a ref}; shift 2 ;;
        --workdir) workdir=${2:?--workdir needs a folder}; shift 2 ;;
        --push) push=1; shift ;;
        --test) run_tests=1; shift ;;
        -h|--help) usage 0 ;;
        -*) echo "publish.sh: unknown option $1" >&2; usage 64 ;;
        *) only+=("$1"); shift ;;
    esac
done
if [ ${#only[@]} -gt 0 ]; then
    for r in "${only[@]}"; do
        case " ${REPOS[*]} " in
            *" $r "*) ;;
            *) echo "publish.sh: no mirror named $r (one of: ${REPOS[*]})" >&2; exit 64 ;;
        esac
    done
    REPOS=("${only[@]}")
fi

# The monorepo: its shared .git folder, so this works from a worktree too.
here=$(cd "$(dirname "$0")/.." && pwd)
source_git=$(git -C "$here" rev-parse --path-format=absolute --git-common-dir)
git -C "$here" rev-parse --verify --quiet "refs/heads/$branch" >/dev/null || {
    echo "publish.sh: no branch $branch in $source_git" >&2
    exit 1
}

# ----- git-filter-repo: found, or installed with pip.

filter_repo=()
find_filter_repo() {
    if git filter-repo --version >/dev/null 2>&1; then
        filter_repo=(git filter-repo)
        return 0
    fi
    local py
    for py in "py -3" python3 python; do
        # shellcheck disable=SC2086
        if $py -m git_filter_repo --version >/dev/null 2>&1; then
            read -r -a filter_repo <<<"$py -m git_filter_repo"
            return 0
        fi
    done
    return 1
}
if ! find_filter_repo; then
    installed=0
    for py in "py -3" python3 python; do
        # shellcheck disable=SC2086
        if $py -m pip --version >/dev/null 2>&1; then
            echo "git-filter-repo is missing: installing it with" \
                "'$py -m pip install --user git-filter-repo'"
            # shellcheck disable=SC2086
            $py -m pip install --user --quiet git-filter-repo
            installed=1
            break
        fi
    done
    if [ $installed = 0 ] || ! find_filter_repo; then
        echo "publish.sh: git-filter-repo is missing and couldn't be installed;" \
            "install it (python -m pip install --user git-filter-repo) and rerun" >&2
        exit 1
    fi
fi

# ----- Each mirror: what it keeps.

# The arguments to git filter-repo for mirror $1.
filter_args() {
    case "$1" in
        lane)
            # Everything but the three projects. `private/` is gitignored and
            # has never been committed; dropping it anyway costs nothing.
            # The compiler's old tests also held Advent of Code puzzle
            # examples (LN-757): the paths they were in are dropped from all
            # history, and the examples written inline in older versions of
            # the .rs and .md files are scrubbed by tools/publish-scrub.txt.
            # (Their current home, projects/advent-of-code/testdata, is part
            # of the project, so it is dropped too.) The scrub list names the
            # examples it removes, so it stays in the monorepo only. It has
            # no comment lines: git filter-repo reads every line as text to
            # replace (a literal line, or `regex:` one, then `==>` and its
            # replacement), so a comment would be scrubbed out of the
            # history. Add a line when more puzzle examples move out of the
            # compiler's tests: one per example input or answer, covering
            # days 1 to 10 of 2015 as they were written in `.rs` and `.md`.
            # The Advent of Code starter kit's old wrapper, tools/new-day.sh,
            # is dropped from all history too: the lane repository holds the
            # language only.
            echo --invert-paths \
                --path projects/advent-of-code/ \
                --path projects/coreutils/ \
                --path projects/examples/ \
                --path private/ \
                --path language/stage0/src/native/testdata/aoc2015_day06_flat.lane \
                --path language/stage0/src/native/testdata/aoc2015_day07_flat.lane \
                --path language/stage0/src/native/testdata/aoc2015_day07_records.lane \
                --path language/stage0/src/native/testdata/aoc2015_day09_flat.lane \
                --path language/stage0/src/native/testdata/aoc2015_day09_records.lane \
                --path language/stage0/src/native/testdata/aoc2015_records.recipe \
                --path tools/publish-scrub.txt \
                --path tools/new-day.sh \
                --replace-text "$here/tools/publish-scrub.txt"
            ;;
        lane-coreutils)
            # Before publication the project briefly carried an Apache-2.0
            # LICENSE and an "independent reimplementation" README; it is
            # GPL-3.0-or-later as a GNU derivative (LN-756). The callback
            # rewrites those versions to the GPL text (see its header).
            echo --subdirectory-filter projects/coreutils \
                --file-info-callback "$here/tools/publish-coreutils-callback.py" \
                --message-callback "$here/tools/publish-coreutils-message.py"
            ;;
        lane-examples) echo --subdirectory-filter projects/examples ;;
        lane-advent-of-code) echo --subdirectory-filter projects/advent-of-code ;;
    esac
}

# The GitHub visibility each mirror must have.
visibility_of() {
    case "$1" in
        lane-advent-of-code) echo PRIVATE ;;
        *) echo PUBLIC ;;
    esac
}

# Files a project mirror must have at its root.
root_files_of() {
    case "$1" in
        lane) echo README.md LICENSE CONTRIBUTING.md language/stage0/Cargo.toml ;;
        lane-coreutils) echo README.md LICENSE lane.bakery cat.lane tests/compare.sh ;;
        lane-examples) echo README.md LICENSE COMPARISON.md ring-buffer-crc/lane.bakery ;;
        lane-advent-of-code) echo README.md LICENSE .gitignore lane.bakery 2015/day01.lane ;;
    esac
}

# Print every history hit in mirror $1 that must not be published: private
# or personal files, secrets, absolute local paths. Prints nothing when
# clean. (Licensed text and puzzle text need a person's reading; see
# CONTRIBUTING.md.)
audit() {
    local dir=$1 hits
    # Every path in every commit, with the commit that adds it.
    hits=$(git -C "$dir" log --format='commit %h' --name-only --no-renames --diff-filter=AMR main |
        awk '/^commit /{c=$2; next} NF{print c" "$0}' |
        grep -E ' (private/|(.*/)?input[^/]*$|.*\.input$|.*\.(pem|key|p12|pfx)$|(.*/)?\.env$|.*id_(rsa|ed25519))' || true)
    [ -z "$hits" ] || printf '%s\n' "$hits" | sed 's/^/  path: /'
    # Lines added anywhere in history that look like secrets or local paths.
    local pattern='ghp_[A-Za-z0-9]{20}|github_pat_|AKIA[0-9A-Z]{16}|BEGIN [A-Z ]*PRIVATE KEY|xox[bp]-[0-9]|sk-[A-Za-z0-9]{32}|[A-Za-z]:[\\/]+Users[\\/]+[A-Za-z0-9]|/home/[a-z][a-z0-9]*/|[A-Za-z]:[\\/]+repos[\\/]'
    hits=$(git -C "$dir" log -p --format='commit %h' --no-renames -G "$pattern" main |
        PAT="$pattern" awk '/^commit /{c=$2; next} /^\+\+\+ b\//{f=substr($0,7); next} /^\+/ && $0 ~ ENVIRON["PAT"] {print c" "f": "substr($0,2,120)}' |
        grep -v -e '<you>' -e ' tools/publish\.sh: ' || true)
    [ -z "$hits" ] || printf '%s\n' "$hits" | sed 's/^/  content: /'
}

# The coreutils callback reads the current LICENSE and README from here,
# with a path Windows Python can open.
if command -v cygpath >/dev/null 2>&1; then
    LANE_MONOREPO=$(cygpath -m "$here")
else
    LANE_MONOREPO=$here
fi
export LANE_MONOREPO

mkdir -p "$workdir"
status=0
unsafe=()
for repo in "${REPOS[@]}"; do
    dir="$workdir/$repo"
    echo "== $repo ($(visibility_of "$repo" | tr 'A-Z' 'a-z'))"
    rm -rf "$dir"
    git clone --quiet --no-local --single-branch --branch "$branch" "$source_git" "$dir"
    # shellcheck disable=SC2046
    # A mirror whose filter fails, misses a root file, or has audit hits is
    # never pushed: an unfiltered clone is the whole monorepo.
    if ! (cd "$dir" && "${filter_repo[@]}" --quiet $(filter_args "$repo")) >"$dir.filter.log" 2>&1; then
        grep -v '^Parsed \|^New history written\|^Completely finished\|^HEAD is now' "$dir.filter.log" || true
        echo "  FILTER FAILED: $repo will not be pushed"
        unsafe+=("$repo")
        status=1
        continue
    fi
    grep -v '^Parsed \|^New history written\|^Completely finished\|^HEAD is now' "$dir.filter.log" || true
    current=$(git -C "$dir" symbolic-ref --short HEAD)
    [ "$current" = main ] || git -C "$dir" branch -m "$current" main
    git -C "$dir" remote remove origin 2>/dev/null || true
    git -C "$dir" remote add origin "https://github.com/$OWNER/$repo.git"
    git -C "$dir" gc --quiet --prune=now

    commits=$(git -C "$dir" rev-list --count main)
    size=$(git -C "$dir" count-objects -vH | sed -n 's/^size-pack: //p')
    tip=$(git -C "$dir" log -1 --format='%h %s' main)
    echo "  folder:  $dir"
    echo "  commits: $commits, packed size $size"
    echo "  tip:     $tip"
    echo "  root:    $(git -C "$dir" ls-tree --name-only main | tr '\n' ' ')"
    missing=()
    for f in $(root_files_of "$repo"); do
        [ -e "$dir/$f" ] || missing+=("$f")
    done
    if [ ${#missing[@]} -gt 0 ]; then
        echo "  MISSING at the root: ${missing[*]}"
        unsafe+=("$repo")
        status=1
    fi
    found=$(audit "$dir")
    if [ -n "$found" ]; then
        echo "  audit hits (history):"
        echo "$found"
        unsafe+=("$repo")
        status=1
    else
        echo "  audit:   no private paths, input files, secrets, or local paths in history"
    fi
    echo "  push:    git -C $dir push -u origin main   ->   https://github.com/$OWNER/$repo"
done

# ----- --test: the compiler's tests in the `lane` mirror, then the
# projects checked with that compiler.

if [ $run_tests = 1 ]; then
    lane_dir="$workdir/lane"
    if [ ! -d "$lane_dir" ]; then
        echo "--test needs the lane mirror (run without naming mirrors, or name lane)" >&2
        exit 1
    fi
    echo "== cargo test in the lane mirror"
    (cd "$lane_dir/language/stage0" && cargo test --locked --no-fail-fast) || status=1
    lane_exe="$lane_dir/language/stage0/target/debug/lane"
    [ -x "$lane_exe" ] || lane_exe="$lane_exe.exe"
    for repo in "${REPOS[@]}"; do
        [ "$repo" = lane ] && continue
        echo "== lane check in $repo"
        failed=0
        checked=0
        while IFS= read -r f; do
            checked=$((checked + 1))
            if ! (cd "$workdir/$repo/$(dirname "$f")" && "$lane_exe" check "$(basename "$f")" >/dev/null 2>&1); then
                echo "  does not check: $f"
                failed=$((failed + 1))
            fi
        done < <(cd "$workdir/$repo" && git ls-files '*.lane')
        echo "  $checked files, $failed that don't check"
        [ $failed = 0 ] || status=1
    done
fi

# ----- --push: each mirror's main, never forced.

if [ $push = 1 ]; then
    for repo in "${REPOS[@]}"; do
        dir="$workdir/$repo"
        if [[ " ${unsafe[*]} " == *" $repo "* ]]; then
            echo "publish.sh: $repo failed its filter or checks above: not pushed" >&2
            continue
        fi
        want=$(visibility_of "$repo")
        if command -v gh >/dev/null 2>&1; then
            have=$(gh repo view "$OWNER/$repo" --json visibility --jq .visibility)
            if [ "$have" != "$want" ]; then
                echo "publish.sh: $OWNER/$repo is $have on GitHub, not $want: not pushed" >&2
                status=1
                continue
            fi
        elif [ "$want" = PRIVATE ]; then
            echo "publish.sh: can't confirm $OWNER/$repo is private (no gh): not pushed" >&2
            status=1
            continue
        fi
        echo "== pushing $repo"
        git -C "$dir" push -u origin main || status=1
    done
else
    echo
    echo "Dry run: nothing pushed. Rerun with --push to push each mirror's main."
fi
exit $status
