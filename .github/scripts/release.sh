#!/usr/bin/env bash
# Version, build number and release checks of the workflows (docs/releasing.md).
#
#   release.sh info <test|release>   version, build number and file names of a build; also
#                                    sets TESSERA_BUILD_NUMBER for the later steps ($GITHUB_ENV)
#   release.sh check-pr              the release check of a pull request into `main` (ci.yml)
#   release.sh check-release         whether a run of release.yml publishes (release.yml)
#
# Results are written as `key=value` lines to $GITHUB_OUTPUT (when set) and printed. Needs the
# whole history and the tags (actions/checkout with `fetch-depth: 0`). Runs with the bash of
# the Linux runners and with Git Bash on Windows, so it uses only git, awk, sed and, for
# check-release, curl.
set -euo pipefail

fail() {
  echo "::error::$*" >&2
  exit 1
}

output() {
  echo "$1=$2"
  if [[ -n "${GITHUB_OUTPUT:-}" ]]; then echo "$1=$2" >>"$GITHUB_OUTPUT"; fi
}

# The workspace version: the first `version = "..."` of Cargo.toml ([workspace.package]).
cargo_version() {
  local version
  version=$(sed -n 's/^version[[:space:]]*=[[:space:]]*"\([^"]*\)".*/\1/p' Cargo.toml | head -n 1)
  [[ -n "$version" ]] || fail "no version in Cargo.toml"
  printf '%s\n' "$version"
}

# major.minor.patch with an optional prerelease (`-rc.1`); the numbers must fit a Windows
# Installer version (at most 255.255.65535). Build metadata (`+...`) is not used.
check_version() {
  local version=$1
  local re='^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(-[0-9A-Za-z-]+(\.[0-9A-Za-z-]+)*)?$'
  [[ "$version" =~ $re ]] || fail "version $version is not major.minor.patch[-prerelease]"
  if ((BASH_REMATCH[1] > 255 || BASH_REMATCH[2] > 255 || BASH_REMATCH[3] > 65535)); then
    fail "version $version does not fit a Windows Installer version (255.255.65535)"
  fi
}

# Every package of the workspace in Cargo.lock has the version of Cargo.toml (the crates take
# it from [workspace.package]; a stale Cargo.lock would also fail `--locked`).
check_lock() {
  local version=$1 stale
  stale=$(awk -v v="$version" '
    /^name = "tessera(-[a-z0-9-]+)?"$/ { name = $3; next }
    name != "" && /^version = / { if ($3 != "\"" v "\"") print name " " $3; name = "" }
  ' Cargo.lock)
  [[ -z "$stale" ]] || fail "Cargo.lock does not follow version $version: $stale (run cargo check)"
}

# Compares two versions by semantic versioning: prints -1, 0 or 1.
semver_cmp() {
  local a=$1 b=$2 a_core b_core a_pre="" b_pre="" i
  a_core=${a%%-*}
  b_core=${b%%-*}
  [[ "$a" == *-* ]] && a_pre=${a#*-}
  [[ "$b" == *-* ]] && b_pre=${b#*-}
  local -a ac bc
  IFS=. read -r -a ac <<<"$a_core"
  IFS=. read -r -a bc <<<"$b_core"
  for i in 0 1 2; do
    if ((10#${ac[i]} < 10#${bc[i]})); then echo -1; return; fi
    if ((10#${ac[i]} > 10#${bc[i]})); then echo 1; return; fi
  done
  # A version without a prerelease is greater than one with.
  if [[ -z "$a_pre" && -z "$b_pre" ]]; then echo 0; return; fi
  if [[ -z "$a_pre" ]]; then echo 1; return; fi
  if [[ -z "$b_pre" ]]; then echo -1; return; fi
  local -a ap bp
  IFS=. read -r -a ap <<<"$a_pre"
  IFS=. read -r -a bp <<<"$b_pre"
  local n=${#ap[@]}
  ((${#bp[@]} > n)) && n=${#bp[@]}
  for ((i = 0; i < n; i++)); do
    # The version with fewer identifiers is lower when all before are equal.
    if ((i >= ${#ap[@]})); then echo -1; return; fi
    if ((i >= ${#bp[@]})); then echo 1; return; fi
    local x=${ap[i]} y=${bp[i]} xn=0 yn=0
    [[ "$x" =~ ^[0-9]+$ ]] && xn=1
    [[ "$y" =~ ^[0-9]+$ ]] && yn=1
    if ((xn && yn)); then
      if ((10#$x < 10#$y)); then echo -1; return; fi
      if ((10#$x > 10#$y)); then echo 1; return; fi
    elif ((xn)); then echo -1; return  # numeric identifiers are lower than alphanumeric ones
    elif ((yn)); then echo 1; return
    elif [[ "$x" < "$y" ]]; then echo -1; return
    elif [[ "$x" > "$y" ]]; then echo 1; return
    fi
  done
  echo 0
}

# The greatest tag v<semver> of the repository, without the `v`; empty if there is none.
greatest_tag() {
  local best="" tag version
  while IFS= read -r tag; do
    version=${tag#v}
    [[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$ ]] || continue
    if [[ -z "$best" || "$(semver_cmp "$version" "$best")" == 1 ]]; then best=$version; fi
  done < <(git tag -l 'v*')
  printf '%s\n' "$best"
}

tag_exists() {
  git rev-parse -q --verify "refs/tags/$1" >/dev/null
}

require_full_history() {
  [[ "$(git rev-parse --is-shallow-repository)" == false ]] ||
    fail "the checkout is shallow; the workflow needs fetch-depth: 0"
}

# The version must be newer than every tag, its tag must not exist, and CHANGELOG.md must have
# its section `## [X.Y.Z]`.
check_new_release() {
  local version=$1 greatest
  tag_exists "v$version" && fail "tag v$version exists already: raise the version (docs/releasing.md)"
  greatest=$(greatest_tag)
  if [[ -n "$greatest" && "$(semver_cmp "$version" "$greatest")" != 1 ]]; then
    fail "version $version is not greater than the latest tag v$greatest"
  fi
  awk -v h="## [$version]" 'index($0, h) == 1 { found = 1 } END { exit !found }' CHANGELOG.md ||
    fail "CHANGELOG.md has no section '## [$version]'"
  echo "Version $version is new (latest tag: ${greatest:+v}${greatest:-none}), changelog section found."
}

cmd_info() {
  local channel=${1:-} version commit build major minor patch
  [[ "$channel" == test || "$channel" == release ]] || fail "usage: release.sh info <test|release>"
  require_full_history
  version=$(cargo_version)
  check_version "$version"
  check_lock "$version"
  # The build number counts the commits (docs/releasing.md, "Build numbers"). A release built
  # from a merge commit on `main` (a push to main, a tag on it, a dry run on main) takes its
  # second parent, the commit of `dev` it was merged from: the release has the number of the
  # test build of the same code. Everything else counts from HEAD.
  commit=HEAD
  if [[ "$channel" == release && ("${GITHUB_REF:-}" == refs/heads/main || "${GITHUB_REF:-}" == refs/tags/*) ]] &&
    git rev-parse -q --verify 'HEAD^2' >/dev/null; then
    commit='HEAD^2'
  fi
  build=$(git rev-list --count "$commit")
  ((build <= 65535)) || fail "build number $build does not fit the fourth field of a file version"
  IFS=. read -r major minor patch <<<"${version%%-*}"
  output version "$version"
  output build "$build"
  output msi "$major.$minor.$patch.$build"
  # The later steps of the job build with this number (crates/build: the fourth field of the
  # file version of the executables).
  if [[ -n "${GITHUB_ENV:-}" ]]; then echo "TESSERA_BUILD_NUMBER=$build" >>"$GITHUB_ENV"; fi
  if [[ "$version" == *-* ]]; then output prerelease true; else output prerelease false; fi
  # Test builds carry the build number in their file names (one flat build folder); a release
  # keeps the names the updater looks for.
  if [[ "$channel" == test ]]; then
    output name "Tessera-$version.$build-windows-x64"
    output sums "Tessera-$version.$build-SHA256SUMS.txt"
  else
    output name "Tessera-$version-windows-x64"
    output sums "SHA256SUMS.txt"
  fi
  echo "Built from $(git rev-parse --short "$commit") ($commit)."
}

cmd_check_pr() {
  # Environment: HEAD_REF and HEAD_REPO of the pull request, REPO (this repository).
  [[ "${HEAD_REF:-}" == dev && "${HEAD_REPO:-}" == "${REPO:-}" ]] ||
    fail "pull requests into main come from dev of this repository, not ${HEAD_REPO:-?}:${HEAD_REF:-?}"
  require_full_history
  local version
  version=$(cargo_version)
  check_version "$version"
  check_lock "$version"
  check_new_release "$version"
}

cmd_check_release() {
  # Environment: GITHUB_EVENT_NAME, GITHUB_REF_TYPE, GITHUB_REF_NAME, GITHUB_SHA and GH_TOKEN.
  require_full_history
  local version
  version=$(cargo_version)
  check_version "$version"
  output version "$version"
  output tag "v$version"
  if [[ "$version" == *-* ]]; then output prerelease true; else output prerelease false; fi
  if [[ "$GITHUB_EVENT_NAME" == workflow_dispatch ]]; then
    echo "::notice::Manual run: a dry run that builds the release artifacts and publishes nothing."
    output publish false
    return
  fi
  [[ "$GITHUB_EVENT_NAME" == push ]] || fail "unexpected event $GITHUB_EVENT_NAME"
  git fetch -q origin main
  if [[ "$GITHUB_REF_TYPE" == tag ]]; then
    # A tag pushed by hand: it must be on `main` and name the version of Cargo.toml.
    [[ "$GITHUB_REF_NAME" == "v$version" ]] ||
      fail "tag $GITHUB_REF_NAME does not match the workspace version $version in Cargo.toml"
    local rc=0
    git merge-base --is-ancestor HEAD FETCH_HEAD || rc=$?
    ((rc != 1)) || fail "tag $GITHUB_REF_NAME is not on main, the release channel"
    ((rc == 0)) || fail "cannot compare $GITHUB_REF_NAME with main"
    # Published already (e.g. by the run of the push to main)? curl, not gh: the runners on
    # helen have no GitHub CLI.
    local status
    status=$(curl -sSL -o /dev/null -w '%{http_code}' -H "Authorization: Bearer $GH_TOKEN" \
      -H 'Accept: application/vnd.github+json' \
      "${GITHUB_API_URL:-https://api.github.com}/repos/$GITHUB_REPOSITORY/releases/tags/$GITHUB_REF_NAME") ||
      fail "cannot look up the release $GITHUB_REF_NAME"
    case "$status" in
      200)
        echo "::notice::The release $GITHUB_REF_NAME exists already; nothing to publish."
        output publish false
        ;;
      404) output publish true ;;
      *) fail "cannot look up the release $GITHUB_REF_NAME (HTTP $status)" ;;
    esac
    return
  fi
  [[ "$GITHUB_REF_NAME" == main ]] || fail "releases are made from main, not $GITHUB_REF_NAME"
  if tag_exists "v$version"; then
    echo "::notice::Tag v$version exists already; nothing to release. A release raises the version first (docs/releasing.md)."
    output publish false
    return
  fi
  check_new_release "$version"
  output publish true
}

case "${1:-}" in
  info) cmd_info "${2:-}" ;;
  check-pr) cmd_check_pr ;;
  check-release) cmd_check_release ;;
  *) fail "usage: release.sh info <test|release> | check-pr | check-release" ;;
esac
