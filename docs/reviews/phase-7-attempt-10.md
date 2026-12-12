# Review Phase 7 – Dokumentation, CI, Release und Paketierung (Versuch 10, Nachtrag: Signieren mit dem Latinum-Zertifikat, PR #29)
**Note: 8.8 / 10** — **BESTANDEN** (Schwelle 8.5)

Reviewer: unabhängiger Review-Agent, Reasoning high.

## Gegenstand und geprüfter Stand

Geprüft wurde der Pull Request #29, Branch `claude/project-thread-qeksid` auf `cbaff3c`, gegen
`origin/dev` (`53e3adf`, zugleich Merge-Basis). Gearbeitet habe ich in einem eigenen Worktree auf
`cbaff3c`, Diff `git diff origin/dev cbaff3c`: ein Commit, neun Dateien (+191/−57).

**Änderung:**

- `packaging/sign.ps1` signiert nur noch mit dem gemeinsamen, selbst ausgestellten
  Latinum-Zertifikat. Die Secrets heißen `LATINUM_SIGN_PFX_BASE64` und `LATINUM_SIGN_PASSWORD`.
- Der Fingerabdruck wird aus dem eingecheckten öffentlichen Teil
  `packaging/latinum-codesign.cer` gelesen. Das Skript bricht ab, wenn
  `docs/installation.md` ihn nicht nennt oder wenn das `.pfx` ein anderes Zertifikat enthält.
- Der Zeitstempel bekommt drei Versuche. Statt `signtool verify /pa` (scheitert bei
  selbst ausgestellten Zertifikaten) prüft `Get-AuthenticodeSignature` jede Datei: Unterzeichner,
  Status und Zeitstempel.
- `package.yml` deklariert die beiden Secrets unter `on.workflow_call.secrets`. Ein Release ohne
  Secrets bricht vor dem Bau ab, ein Testbuild ohne Secrets bleibt unsigniert und gibt eine
  Warnung aus.
- `testbuild.yml` und `release.yml` reichen nur noch diese beiden Secrets weiter, statt
  `secrets: inherit`.
- Dazu Doku (`docs/installation.md`, `docs/releasing.md`), ein CHANGELOG-Eintrag und
  `*.cer binary` in `.gitattributes`.

Kriterien, Gewichte und Strenge sind die der Phase-7-Berichte (zuletzt Versuch 9). Am
Produktcode habe ich nichts geändert. Mein Konsistenztest liegt unter
`review-tests/phase-7-attempt-10.sh`.

### Zusammenfassung

- **Zertifikat und Doku stimmen überein.** `openssl x509 -inform DER -in
  packaging/latinum-codesign.cer -noout -fingerprint -sha1` ergibt
  `AC:BC:5C:A4:96:DA:5A:78:04:8D:72:57:EF:C9:73:87:4D:52:33:E3`. Das ist genau der Fingerabdruck in
  `docs/installation.md:82,95`, `docs/releasing.md:177` und in der Commit-Nachricht.
  - Weitere Werte: Subject = Issuer = `CN=Latinum`, RSA 3072, `sha256WithRSAEncryption`, gültig
    2026-12-02 17:37:17 bis 2036-11-29 17:37:17 UTC.
  - Erweiterungen: `basicConstraints CA:FALSE` (critical), `keyUsage digitalSignature` (critical),
    `extendedKeyUsage codeSigning`.
  - Das Zertifikat kann also keine anderen Zertifikate ausstellen. Das begrenzt das Risiko, wenn
    ein Nutzer es nach der Anleitung in *Trusted Root* aufnimmt. Gut gewählt.
- **Reihenfolge stimmt:** Prüfen der Versionsressourcen → Exe signieren
  (`package.yml:130-139`, alle sechs Programme samt `tessera-streamdeck.exe`) → Zip und
  Stream-Deck-Paket aus den signierten Exe → MSI (`:194-205`) → MSI signieren (`:218-224`) →
  Prüfsummen (`:226-235`) → Upload und Buildordner.
- **Verhalten ohne Secrets:**
  - Release: `package.yml:86-92` bricht vor dem Checkout ab, also auch vor `cargo test`.
  - Testbuild: Beide Signierschritte werden übersprungen, `:141-144` gibt eine `::warning::` aus.
  - Weil der Release-Lauf vorher abbricht, ist der Text „the test build is not signed“ richtig.
- **Wiederverwendbarer Workflow:**
  - `on.workflow_call.secrets` hat beide Einträge mit `required: false`. YAML habe ich geparst,
    die Aufrufer übergeben genau diese zwei Namen.
  - `secrets.*` ist im `env` auf Job-Ebene erlaubt, `env.SIGNING` im `if` eines Schritts auch.
  - Ein fehlendes Secret wird zur leeren Zeichenkette, `SIGNING` ist dann `false`.
  - `package.yml` nutzt sonst kein Secret (`git grep secrets.`), es fällt also nichts weg, was
    früher über `inherit` kam.
- **Sicherheit:**
  - Das PFX geht nur über `env` des jeweiligen Schritts hinein, nicht auf Job-Ebene.
  - Es wird nach `RUNNER_TEMP` geschrieben und im `finally` gelöscht (`sign.ps1:46-79`). Bei
    einem Abbruch räumt der Runner `RUNNER_TEMP` ohnehin.
  - Der Schlüssel wird für den Fingerabdruck mit `EphemeralKeySet` geladen, also nicht
    gespeichert.
  - Die Fehlermeldung beim Öffnen des PFX enthält weder die Ausnahme noch das Passwort
    (`:53-55`).
  - Kein `Write-*`, kein `Set-PSDebug` und kein `-Verbose` gibt Werte aus. GitHub maskiert beide
    Secrets zusätzlich.
  - Das Passwort steht für die Dauer des Aufrufs auf der Kommandozeile von `signtool`. Das sagt
    die Doku offen (`docs/releasing.md:197-198`).
  - Angenommen wird nur das Latinum-Zertifikat, und zwar doppelt: einmal vor dem Signieren (PFX)
    und einmal danach (Unterzeichner jeder Datei).
- **Schwächen:**
  - Die Secrets sind reine Repo-Secrets ohne Environment oder Branch-Beschränkung (N1).
  - Ein Doku-Kommentar im Updater ist veraltet (N2).
  - Der Satz zu SmartScreen ist missverständlich (N3).
  - Die Prüfung nimmt `UnknownError` als Sammelstatus an (N4).
  - Vor dem Merge prüft kein Test die Übereinstimmung von Zertifikat und Doku (N5).

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Doku: Vollständigkeit & Genauigkeit | 30 % | 8.7 | **Stark:** <ul><li>Fingerabdruck, Subject, Schlüssellänge und Ablaufdatum stimmen mit der `.cer` überein.</li><li>Die Prüfung in PowerShell (`installation.md:76-86`) und das optionale Vertrauen (`:88-104`) sind korrekt. Das Zertifikat wird erst nach dem Abgleich des Fingerabdrucks exportiert und importiert, es gibt einen Rückweg (`certlm.msc`) und den Hinweis, dass alle Latinum-Apps mit vertraut werden.</li><li>`releasing.md:174-205` beschreibt Secrets, Skriptverhalten, die Grenzen (Passwort auf der Kommandozeile) und die Erneuerung genau.</li><li>Der Abschnitt zum öffentlich vertrauenswürdigen Zertifikat ist sauber abgegrenzt.</li><li>Der Updater-Abschnitt in `installation.md:311-314` ist angepasst.</li></ul>**Abzüge:** <ul><li>N2: `crates/daemon/src/updater.rs:23` sagt weiter „The files are not signed“.</li><li>N3: Laut `installation.md:71-73` verschwinde die SmartScreen-Warnung, wenn man dem Zertifikat vertraut.</li><li>Der Umbruch „The status / is / `UnknownError`“ (`:82-84`) ist ein Schönheitsfehler.</li></ul> |
| CI-Qualität | 20 % | 8.8 | **Stark:** <ul><li>`on.workflow_call.secrets` ist korrekt, und die Aufrufer übergeben die Secrets ausdrücklich. Das ist besser als `inherit`.</li><li>Der Release bricht früh ab, bevor Bauzeit verbraucht ist.</li><li>Die Wiederholung mit wachsender Pause (5 s, 10 s) prüft `$LASTEXITCODE` richtig.</li><li>Es wird geprüft, ob jede Datei vorhanden ist, bevor `signtool` läuft.</li><li>`git diff --check` ist sauber.</li></ul>**Abzüge:** <ul><li>N5: Die Prüfung von Doku und Fingerabdruck läuft erst beim Signieren, also nach dem Merge auf `dev`. `docs/releasing.md` deckt sie nicht ab.</li><li>`actionlint` konnte ich hier nicht ausführen, ich habe die Ausdrücke von Hand und mit einem YAML-Parser geprüft.</li><li>Es gab noch keinen echten Lauf mit Secrets.</li></ul> |
| Release/Paketierung | 20 % | 9.0 | **Stark:** <ul><li>Die Reihenfolge Exe → MSI → MSI signieren → Prüfsummen bleibt erhalten.</li><li>Alle ausgelieferten Programme sind abgedeckt, auch das im Zip und im Stream-Deck-Paket.</li><li>Ein Release wird nie unsigniert veröffentlicht.</li><li>Fehlt der Zeitstempel, scheitert der Bau. So endet die Signatur nicht mit dem Zertifikat.</li><li>Das Ablaufdatum wird vorab geprüft.</li></ul>**Abzüge:** <ul><li>N4 (Sammelstatus `UnknownError`).</li><li>Noch kein Lauf auf Windows. Ob `TimeStamperCertificate` bei RFC-3161-Zeitstempeln gefüllt ist, zeigt erst der echte Lauf. Fehlt es, schlägt der Bau fehl, statt unbemerkt durchzugehen.</li><li>Die offenen Punkte P7v8-N2 bis N4 bleiben unverändert.</li></ul> |
| Enterprise-Readiness | 15 % | 8.6 | **Stark:** <ul><li>Der Fingerabdruck ist fest an die eingecheckte `.cer` gebunden.</li><li>Der Schlüssel wird nicht gespeichert, das PFX wird gelöscht.</li><li>Der Workflow bekommt nur die zwei Secrets.</li><li>Mit einer Publisher-Regel werden AppLocker und WDAC möglich.</li><li>Das Zertifikat ist auf Code Signing beschränkt (KU/EKU, `CA:FALSE`).</li></ul>**Abzüge:** <ul><li>N1: Der gemeinsame Schlüssel von fünf Apps liegt als Repo-Secret ohne Environment. Jeder Workflow-Lauf auf einem beliebigen Branch kann ihn nutzen.</li><li>Das Passwort steht auf der Kommandozeile (dokumentiert, auf helen hingenommen).</li></ul> |
| Migration von komorebi | 5 % | 9.0 | Unberührt. |
| Konsistenz & Feinschliff | 10 % | 9.0 | **Positiv:** <ul><li>Ein gezielter Commit mit genauer Nachricht.</li><li>`Co-Authored-By` ohne Modellnamen.</li><li>Der CHANGELOG-Eintrag steht unter *Unreleased → Security*.</li><li>`*.cer binary` verhindert eine Umwandlung der Zeilenenden.</li><li>Die Kommentare in `package.yml` und `sign.ps1` sind auf dem neuen Stand.</li><li>Der PR zielt auf `dev`.</li></ul>**Abzüge:** <ul><li>Der Zeilenumbruch in `installation.md:82-84`.</li><li>Der veraltete Updater-Kommentar (N2).</li></ul> |

**Rechnung:** 0.30·8.7 + 0.20·8.8 + 0.20·9.0 + 0.15·8.6 + 0.05·9.0 + 0.10·9.0
= 2.610 + 1.760 + 1.800 + 1.290 + 0.450 + 0.900 = **8.810 ≈ 8.8**

## Status der früheren Befunde

| Befund | Status | Beleg |
|---|---|---|
| P7v9-N1 Voraussetzungen des Windows-Runners | behoben (vor diesem PR) | `HANDOFF.md:42` nennt .NET SDK und `api.nuget.org` |
| P7v8-N2 Attestierung mit `refs/tags/…` | unverändert offen, nicht Gegenstand | `docs/releasing.md` (Build provenance) unberührt |
| P7v8-N3 Tag ohne Release nach „Re-run all jobs“ | unverändert offen, nicht Gegenstand | `release.yml` nur bei `secrets:` geändert |
| P7v8-N4 Kollision im Buildordner | unverändert offen, nicht Gegenstand | `package.yml:245-258` unverändert |
| P7v8-N5 kein regulärer Test für `release.sh` | unverändert offen, nicht Gegenstand | `ci.yml` unberührt |

## Gefundene Probleme

### Kritisch
Keine gefunden.

### Hoch
Keine gefunden.

### Mittel
Keine gefunden.

### Niedrig

- **P7v10-N1: Signierschlüssel als Repo-Secret ohne Environment oder Branch-Beschränkung.**
  `.github/workflows/package.yml:73,134,222`, `docs/releasing.md:180-186`.
  - `LATINUM_SIGN_PFX_BASE64` und `LATINUM_SIGN_PASSWORD` sind reine Repository-Secrets.
  - Jeder Workflow, den ein Push oder ein PR aus demselben Repository startet, kann sie lesen.
    Bei `pull_request` aus einem Branch des Repos gilt die Workflow-Datei des Branches.
  - Dazu kommt `testbuild.yml` per `workflow_dispatch` „of any branch“: Damit lässt sich
    beliebiger Branch-Code mit dem Latinum-Schlüssel signieren.
  - Der Schlüssel ist für fünf Apps derselbe, und Nutzer legen das Zertifikat nach der Anleitung
    in *Trusted Root* und *Trusted Publishers*.
  - `docs/releasing.md:221-224` empfiehlt für einen künftigen Signierdienst selbst ein
    *Environment* mit Freigabe. Für Latinum fehlt jede Beschränkung, und die Doku nennt diese
    Angriffsfläche nicht.
  - **Behebung:**
    - Die Secrets in ein Environment (z. B. `signing`) verschieben, mit Deployment-Branch-Regel
      `dev`, `main` und Tags `v*`, ohne Freigabe, damit Testbuilds automatisch bleiben.
    - Im Job `package` `environment: signing` setzen, wahlweise nur wenn `SIGNING` gebraucht
      wird.
    - In `releasing.md` erwähnen. Ein Testbuild von Hand auf einem anderen Branch bliebe dann
      unsigniert.
  - Niedrig, weil nur der Auftraggeber und seine Agenten pushen dürfen und das Zertifikat nicht
    öffentlich vertrauenswürdig ist.
- **P7v10-N2: Veralteter Doku-Kommentar im Updater.** `crates/daemon/src/updater.rs:23`.
  - Dort steht weiter „The files are not signed: the checksum guards …“.
  - `docs/installation.md:311` ist richtig angepasst („The updater checks the checksum, not the
    signature“).
  - **Behebung:** den Satz im Modulkommentar entsprechend ändern (keine Codeänderung).
- **P7v10-N3: SmartScreen-Aussage missverständlich.** `docs/installation.md:71-73`.
  - „SmartScreen still warns … and the administrator prompt shows an unknown publisher, unless
    you trust the certificate“ liest sich so, als verschwinde auch die SmartScreen-Warnung, wenn
    man dem Zertifikat vertraut.
  - SmartScreen bewertet die Reputation bei Microsoft und nicht den lokalen Zertifikatsspeicher.
    Bei Dateien mit Download-Markierung warnt es in der Regel weiter.
  - Nur die Angabe des Herausgebers in der UAC-Abfrage und die Publisher-Regeln hängen am
    lokalen Vertrauen.
  - **Behebung:** den Satz teilen, etwa „SmartScreen warns … (trusting the certificate does not
    change that; it builds reputation only for publicly trusted certificates). The administrator
    prompt shows an unknown publisher unless you trust the certificate (below).“
- **P7v10-N4: `UnknownError` wird als Sammelstatus angenommen.** `packaging/sign.ps1:82,87`.
  - PowerShell bildet auf `UnknownError` alle WinVerifyTrust-Fehler ab, die es nicht eigens
    kennt. Das ist nicht nur `CERT_E_UNTRUSTEDROOT`, sondern auch z. B. falsche
    Schlüsselverwendung, Kettenfehler oder eine fehlerhaft formatierte Signatur.
  - Die Integrität bleibt durch `HashMismatch` (eigener Status), den Abgleich des Fingerabdrucks
    und die Pflicht zum Zeitstempel weitgehend geschützt. Die Aussage im Kommentar „an intact
    signature“ ist aber stärker als die Prüfung.
  - **Behebung:**
    - Entweder zusätzlich `$signature.StatusMessage` bzw. den Win32-Code auf „untrusted root“
      einschränken.
    - Oder besser die Kette mit .NET prüfen: `X509Chain` mit
      `ChainPolicy.TrustMode = CustomRootTrust`, `CustomTrustStore` = die eingecheckte `.cer`,
      `RevocationMode = NoCheck`. Dann ist `Valid` ohne Import auf dem Runner zu erwarten.
- **P7v10-N5: Kein Test vor dem Merge für Zertifikat, Doku und Workflows.**
  `packaging/sign.ps1:24-29`, `.github/workflows/ci.yml`.
  - Dass `installation.md` den Fingerabdruck der `.cer` nennt, prüft das Skript erst beim
    Signieren, also im Testbuild nach dem Merge auf `dev`.
  - `docs/releasing.md:177` prüft niemand.
  - Kein CI-Schritt prüft die Secret-Namen in den Aufrufern oder das Fehlen von
    `secrets: inherit`.
  - `review-tests/phase-7-attempt-10.sh` macht das mit `openssl` und `git grep`: Subject,
    Schlüssellänge, Ablaufdatum, EKU, Fingerabdruck in beiden Doku-Dateien, keine andere
    40-stellige Hex-Kennung dort, die Secrets der Aufrufer, keine Reste von `WINDOWS_CERT_`.
  - **Behebung:** den Test in `ci.yml` übernehmen (Linux-Job, `openssl` ist auf
    `ubuntu-latest` und `helen-linux` vorhanden). Damit fällt eine Abweichung schon im PR auf.

### Hinweise (kein Befund)

- **Fehlermeldung beim PFX:** Der `catch` in `sign.ps1:53-55` verschluckt die Ursache. Das ist
  für die Geheimhaltung richtig. Die Meldung „wrong password or damaged file“ kann aber
  irreführen, wenn `EphemeralKeySet` mit einem alten CSP-Schlüssel scheitert. Wahlweise den
  Ausnahmetyp (ohne Text) mit ausgeben.
- **`$PSNativeCommandUseErrorActionPreference`:** Die Wiederholung in `sign.ps1:69-76` setzt
  voraus, dass ein Exit-Code ungleich 0 keinen Fehler auslöst. Das ist der Standard in PS 7.4/7.5
  und im Runner-Wrapper. Wer das auf helen im Profil einschaltet, verliert die Wiederholung. Ein
  `$PSNativeCommandUseErrorActionPreference = $false` am Skriptanfang würde das absichern.
- **`/du`:** `sign.ps1:71` nennt weiter `https://github.com/axelcypher/windowmanager`, die Doku
  teils schon `axelcypher/tessera-wm`. Das war schon vorher so, und GitHub leitet um.
- **Self-signed mit `CA:FALSE` in *Trusted Root*:** Windows nimmt ein selbst ausgestelltes
  End-Zertifikat dort als Vertrauensanker an. Ob der Status nach dem Import wirklich `Valid` ist,
  zeigt erst ein Versuch auf Windows (siehe unten).
- **Passwort auf der Kommandozeile:** Die Alternative (PFX in einen Zertifikatsspeicher
  importieren und mit `/sha1` signieren) würde den Schlüssel im Profil des Runner-Benutzers
  speichern. Die gewählte, dokumentierte Abwägung ist vertretbar.

## Testlauf

- **Arbeitskopie:** Worktree auf `cbaff3c`, Diff gegen `origin/dev` (`53e3adf`).
  `git diff --check`: sauber.
- **Zertifikat:** `openssl x509 -inform DER … -fingerprint -sha1 -sha256 -subject -issuer -dates
  -ext …` (Werte siehe Zusammenfassung). Der SHA-1-Fingerabdruck stimmt mit allen Stellen in Doku
  und Commit überein.
- **Workflows:** mit `PyYAML` geparst. `package.yml` hat
  `on.workflow_call.secrets.{LATINUM_SIGN_PFX_BASE64, LATINUM_SIGN_PASSWORD}` mit
  `required: false`, beide Aufrufer übergeben genau diese. `git grep` findet kein
  `secrets: inherit` und kein `WINDOWS_CERT_` mehr (außer `docs/reviews/`). `actionlint` war in
  dieser Umgebung nicht verfügbar.
- **Review-Test:** `bash review-tests/phase-7-attempt-10.sh` gibt `OK` aus.
- **PowerShell:** von Hand gelesen, weil `pwsh` hier fehlt. Geprüft habe ich:
  - Gültigkeit der Bezeichner (`EphemeralKeySet`, `Get-AuthenticodeSignature -LiteralPath`,
    `Select-String -SimpleMatch -Quiet`);
  - Geltungsbereich von `$certificate` und `$thumbprint` über die `try`-Blöcke;
  - Ablauf von `finally`;
  - Abbruch der Schleife;
  - das `if/elseif` als Ausdruck bei `$problem`.
- **Nicht ausgeführt:** kein Windows-Lauf, kein `signtool`, kein echter Zeitstempel. `cargo fmt`,
  `clippy` und `--target x86_64-pc-windows-gnu` sind entfallen, weil der Commit keinen Rust-Code
  ändert.

## Nur mit echtem CI-Lauf prüfbar

1. Testbuild auf helen mit Secrets: Das PFX lässt sich mit `EphemeralKeySet` öffnen, `signtool`
   signiert mit Zeitstempel, und `Get-AuthenticodeSignature` meldet `UnknownError` (oder `Valid`,
   wenn das Zertifikat auf helen schon vertraut ist) mit gefülltem `TimeStamperCertificate`, für
   Exe und MSI.
2. Ein Release ohne Secrets (z. B. Probelauf per `workflow_dispatch` in einem Fork) bricht im
   Schritt „Require the signing certificate“ ab.
3. Auf einem Windows-PC nach dem Import nach `installation.md:93-98`: Status `Valid`, UAC zeigt
   *Latinum*.

## Begründung der Note

- **Stark:**
  - Das Signieren ist durchdacht auf ein einziges, festes Zertifikat gebunden, doppelt geprüft
    und für Releases verpflichtend.
  - Der Schlüssel wird nicht gespeichert.
  - Die Reihenfolge stimmt.
  - Die Doku ist bis auf zwei Sätze genau und benennt die eigenen Grenzen offen.
- **Warum nicht höher:**
  - Der gemeinsame Schlüssel liegt ohne Branch-Beschränkung (N1).
  - Es gibt zwei kleine Doku-Fehler (N2, N3).
  - Die Statusprüfung ist weiter als beschrieben (N4).
  - Ein Test vor dem Merge fehlt (N5).
  - Ein Lauf auf Windows steht aus.
- **Ergebnis:** 8.8 liegt über der Schwelle von 8.5, also **BESTANDEN**.

## Was für 8.5 fehlt

Nichts; die Schwelle ist erreicht. Zu beheben bleiben P7v10-N1 bis N5 (alle Niedrig), dazu weiter
P7v8-N2 bis N5.

Schulnote (1–6): 2 – Sauber an das Latinum-Zertifikat gebundenes, doppelt geprüftes Signieren in
richtiger Reihenfolge mit genauer Doku; offen sind nur kleinere Punkte (Secret ohne
Branch-Beschränkung, ein veralteter Kommentar, ein missverständlicher SmartScreen-Satz).
