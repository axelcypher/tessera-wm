#!/usr/bin/env bash
# Review test Phase 7, attempt 13 (PR #30, follow-up: signing secrets only on main or to a published release):
# mutation probes for .github/scripts/check-signing.sh. Each probe clones the current commit into
# a temporary directory, changes one workflow there (the repository itself stays untouched) and
# expects check-signing.sh to fail ("caught") or, where noted, documents that it passes ("MISSED").
# Run from the repository root: bash review-tests/phase-7-attempt-13.sh
set -uo pipefail
root=$(git rev-parse --show-toplevel)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

probe() { # name, python snippet that edits files relative to the clone (cwd)
  local name=$1 edit=$2 dir="$tmp/$RANDOM$RANDOM"
  git clone -q --local "$root" "$dir" 2>/dev/null && git -C "$dir" checkout -q "$(git -C "$root" rev-parse HEAD)"
  (cd "$dir" && python3 -c "$edit" && git add -A .github >/dev/null)
  if (cd "$dir" && bash .github/scripts/check-signing.sh >/dev/null 2>&1); then
    echo "MISSED  $name"
  else
    echo "caught  $name"
  fi
}

R=.github/workflows/release.yml
T=.github/workflows/testbuild.yml
G="(github.ref == 'refs/heads/main' || needs.check.outputs.publish == 'true')"

echo "baseline: $(cd "$root" && bash .github/scripts/check-signing.sh >/dev/null 2>&1 && echo OK || echo FAIL)"
probe "unchanged clone (must be MISSED, i.e. pass)" "pass"
probe "release.yml: guard removed (old expression)" "
p='$R'; s=open(p).read(); s=s.replace(\"$G && secrets.LATINUM_SIGN_PASSWORD || ''\", 'secrets.LATINUM_SIGN_PASSWORD'); open(p,'w').write(s)"
probe "release.yml: && after the guard slipped to ||" "
p='$R'; s=open(p).read(); s=s.replace(\"$G && secrets.LATINUM_SIGN_PFX_BASE64\", \"$G || secrets.LATINUM_SIGN_PFX_BASE64\"); open(p,'w').write(s)"
probe "release.yml: guard widened (|| github.event_name == 'workflow_dispatch')" "
p='$R'; s=open(p).read(); s=s.replace(\"needs.check.outputs.publish == 'true')\", \"needs.check.outputs.publish == 'true' || github.event_name == 'workflow_dispatch')\"); open(p,'w').write(s)"
probe "testbuild.yml: guard dev -> feature" "
p='$T'; s=open(p).read(); s=s.replace(\"refs/heads/dev' && secrets.LATINUM_SIGN_PASSWORD\", \"refs/heads/feature' && secrets.LATINUM_SIGN_PASSWORD\"); open(p,'w').write(s)"
probe "release.yml: a second job reads the password" "
p='$R'; s=open(p).read(); s+='\n  extra:\n    runs-on: ubuntu-latest\n    steps:\n      - run: echo hi\n        env:\n          X: \${{ secrets.LATINUM_SIGN_PASSWORD }}\n'; open(p,'w').write(s)"
probe "new workflow other.yml reads secrets.LATINUM_SIGN_PASSWORD" "
open('.github/workflows/other.yml','w').write('on: workflow_dispatch\njobs:\n  a:\n    runs-on: ubuntu-latest\n    steps:\n      - run: echo\n        env:\n          X: \${{ secrets.LATINUM_SIGN_PASSWORD }}\n')"
probe "new workflow other.yaml (.yaml) reads the secret" "
open('.github/workflows/other.yaml','w').write('on: workflow_dispatch\njobs:\n  a:\n    runs-on: ubuntu-latest\n    steps:\n      - run: echo\n        env:\n          X: \${{ secrets.LATINUM_SIGN_PASSWORD }}\n')"
probe "release.yml: guard back to the tag rule (startsWith refs/tags/v)" "
p='$R'; s=open(p).read(); s=s.replace(\"needs.check.outputs.publish == 'true')\", \"startsWith(github.ref, 'refs/tags/v'))\"); open(p,'w').write(s)"
probe "release.yml: publish compared with != 'false'" "
p='$R'; s=open(p).read(); s=s.replace(\"needs.check.outputs.publish == 'true')\", \"needs.check.outputs.publish != 'false')\"); open(p,'w').write(s)"
echo "-- now caught by the wider search (limits of attempt 12):"
probe "new workflow reads secrets['LATINUM_SIGN_PASSWORD'] (index syntax)" "
open('.github/workflows/other.yml','w').write('on: workflow_dispatch\njobs:\n  a:\n    runs-on: ubuntu-latest\n    steps:\n      - run: echo\n        env:\n          X: \${{ secrets[\'LATINUM_SIGN_PASSWORD\'] }}\n')"
probe "new workflow reads secrets.latinum_sign_password (lower case)" "
open('.github/workflows/other.yml','w').write('on: workflow_dispatch\njobs:\n  a:\n    runs-on: ubuntu-latest\n    steps:\n      - run: echo\n        env:\n          X: \${{ secrets.latinum_sign_password }}\n')"
probe "new workflow dumps toJSON(secrets)" "
open('.github/workflows/other.yml','w').write('on: workflow_dispatch\njobs:\n  a:\n    runs-on: ubuntu-latest\n    steps:\n      - run: echo\n        env:\n          X: \${{ toJSON(secrets) }}\n')"
echo "-- remaining limits (second reader inside an allowed caller, other spelling):"
probe "release.yml: a second job reads secrets.latinum_sign_password (lower case)" "
p='$R'; s=open(p).read(); s+='\n  extra:\n    runs-on: ubuntu-latest\n    steps:\n      - run: echo hi\n        env:\n          X: \${{ secrets.latinum_sign_password }}\n'; open(p,'w').write(s)"
probe "release.yml: a second job dumps toJSON(secrets)" "
p='$R'; s=open(p).read(); s+='\n  extra:\n    runs-on: ubuntu-latest\n    steps:\n      - run: echo hi\n        env:\n          X: \${{ toJSON(secrets) }}\n'; open(p,'w').write(s)"
