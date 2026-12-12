#!/usr/bin/env bash
# Review test Phase 7, attempt 10 (PR #29, Latinum signing): consistency of the public
# certificate, the documentation and the workflows. Run from the repository root.
set -euo pipefail
fail=0
cer=packaging/latinum-codesign.cer
thumb=$(openssl x509 -inform DER -in "$cer" -noout -fingerprint -sha1 | sed 's/.*=//; s/://g')
echo "thumbprint of $cer: $thumb"
[[ $(openssl x509 -inform DER -in "$cer" -noout -subject) == "subject=CN = Latinum" ]] || { echo "FAIL subject"; fail=1; }
openssl x509 -inform DER -in "$cer" -noout -text | grep -q "Public-Key: (3072 bit)" || { echo "FAIL key size"; fail=1; }
openssl x509 -inform DER -in "$cer" -noout -enddate | grep -q "Nov 29 .* 2036" || { echo "FAIL notAfter"; fail=1; }
openssl x509 -inform DER -in "$cer" -noout -ext extendedKeyUsage | grep -q "Code Signing" || { echo "FAIL EKU"; fail=1; }
for doc in docs/installation.md docs/releasing.md; do
  n=$(grep -c "$thumb" "$doc" || true)
  echo "$doc names the thumbprint $n time(s)"; [[ $n -ge 1 ]] || fail=1
  # every 40-hex string in the doc must be this thumbprint
  others=$(grep -oE '\b[0-9A-F]{40}\b' "$doc" | grep -v "$thumb" || true)
  [[ -z $others ]] || { echo "FAIL other thumbprint in $doc: $others"; fail=1; }
done
# The callers pass exactly the two secrets; nobody uses secrets: inherit or the old names.
for wf in .github/workflows/testbuild.yml .github/workflows/release.yml; do
  grep -q "LATINUM_SIGN_PFX_BASE64: \${{ secrets.LATINUM_SIGN_PFX_BASE64 }}" "$wf" || { echo "FAIL $wf PFX"; fail=1; }
  grep -q "LATINUM_SIGN_PASSWORD: \${{ secrets.LATINUM_SIGN_PASSWORD }}" "$wf" || { echo "FAIL $wf password"; fail=1; }
done
if git grep -n -e "secrets: inherit" -e "WINDOWS_CERT_" -- .github packaging docs ':!docs/reviews' | grep -v "no \`secrets: inherit\`"; then
  echo "FAIL leftovers above"; fail=1
fi
[[ $fail -eq 0 ]] && echo "OK" || { echo "FAILED"; exit 1; }
