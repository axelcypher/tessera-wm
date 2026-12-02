#!/usr/bin/env bash
# Checks that the public part of the Latinum code signing certificate, the documentation and the
# workflows agree (adopted from review-tests/phase-7-attempt-10.sh, finding P7v10-N5), so a
# mismatch fails the pull request instead of the first signed build after the merge:
#  * packaging/latinum-codesign.cer is a code signing certificate for CN=Latinum;
#  * docs/installation.md and docs/releasing.md name its SHA-1 thumbprint, and no other one;
#  * testbuild.yml and release.yml pass exactly the two signing secrets to package.yml, and no
#    workflow uses `secrets: inherit` or the old WINDOWS_CERT_* names.
# Run from the repository root; needs git and sha1sum, and openssl for the subject and purpose
# (skipped with a notice where it is missing).
set -euo pipefail
fail=0
cer=packaging/latinum-codesign.cer
# Windows shows the SHA-1 of the DER encoding as the thumbprint.
thumb=$(sha1sum "$cer" | cut -c1-40 | tr 'a-f' 'A-F')
echo "thumbprint of $cer: $thumb"
if command -v openssl > /dev/null; then
  subject=$(openssl x509 -inform DER -in "$cer" -noout -subject)
  [[ $subject == "subject=CN = Latinum" || $subject == "subject=CN=Latinum" ]] || { echo "::error::$cer: unexpected $subject"; fail=1; }
  openssl x509 -inform DER -in "$cer" -noout -ext extendedKeyUsage | grep -q "Code Signing" ||
    { echo "::error::$cer is not a code signing certificate"; fail=1; }
else
  echo "::notice::openssl is missing; subject and purpose of $cer not checked"
fi
for doc in docs/installation.md docs/releasing.md; do
  if ! grep -q "$thumb" "$doc"; then echo "::error::$doc does not name the thumbprint $thumb"; fail=1; fi
  others=$(grep -oE '\b[0-9A-F]{40}\b' "$doc" | grep -v "$thumb" || true)
  [[ -z $others ]] || { echo "::error::$doc names another thumbprint: $others"; fail=1; }
done
for wf in .github/workflows/testbuild.yml .github/workflows/release.yml; do
  for secret in LATINUM_SIGN_PFX_BASE64 LATINUM_SIGN_PASSWORD; do
    grep -qE "^ +$secret: \\$\\{\\{ (.* && )?secrets\\.$secret( \\|\\| '')? \\}\\}$" "$wf" ||
      { echo "::error::$wf does not pass $secret"; fail=1; }
  done
done
if git grep -n -E -e '^\s*secrets:\s*inherit' -e 'WINDOWS_CERT_' -- .github ':!.github/scripts/check-signing.sh'; then
  echo "::error::leftovers above (secrets: inherit or WINDOWS_CERT_*)"; fail=1
fi
[[ $fail -eq 0 ]] && echo "OK" || exit 1
