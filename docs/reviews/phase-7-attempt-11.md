# Review Phase 7 – Dokumentation, CI, Release und Paketierung (Versuch 11, Nachprüfung: P7v10-N1 bis N5)
**Note: 9.0 / 10** — **BESTANDEN** (Schwelle 8.5)

Reviewer: unabhängiger Review-Agent, Reasoning high.

## Gegenstand und geprüfter Stand

Geprüft wurde nur die Nachbesserung `5692d03` („Signing: findings of phase 7 attempt 10 (8.8) fixed“) auf
`cbaff3c`, Diff `git diff cbaff3c 5692d03`: elf Dateien, davon neu `.github/scripts/check-signing.sh`, der Job
`signing` in `ci.yml`, der Bericht von Versuch 10 und das Reviewer-Skript `review-tests/phase-7-attempt-10.sh`.
Gearbeitet habe ich in einem eigenen Worktree auf `5692d03`. Am Produktcode habe ich nichts geändert.

Kriterien, Gewichte und Strenge sind die von Versuch 10.

### Zusammenfassung

- **P7v10-N2, N3 und N5 sind wirksam behoben.**
  - `check-signing.sh` läuft grün (`OK`).
  - Gegenproben im Worktree schlagen wie erwartet fehl:
    - ein geänderter Fingerabdruck in `releasing.md` (zwei Fehlermeldungen: fehlt, fremder Wert),
    - ein falscher Secret-Ausdruck in `testbuild.yml`,
    - ein angehängtes `secrets: inherit` in `release.yml`.
- **N4 (`UnknownError` als Sammelstatus)** ist teilweise umgesetzt:
  - `NotTrusted` fällt aus der Liste (`sign.ps1:88`).
  - Den Verzicht auf eine Kettenprüfung mit `X509Chain` begründet `docs/reviews/README.md` vertretbar: Der
    Unterzeichner ist fest auf den Fingerabdruck der `.cer` geprüft, `HashMismatch` hat einen eigenen Status, und
    ein Zeitstempel ist Pflicht.
- **N1** ist teilweise umgesetzt. Testbuilds bekommen die Secrets nur noch auf `refs/heads/dev`. Die Environment
  mit Branch-Regel ist als Einstellung des Repositorys dem Auftraggeber überlassen. Das ist vertretbar, aber:
  - Der Probelauf von *Release* auf einem beliebigen Branch bekommt die Secrets weiter und signiert (P7v11-N1).
  - Die Doku nennt die Einschränkung und das Restrisiko nicht (P7v11-N2).
- **`NotTrusted`** ist in Code (`sign.ps1:81-88`), `installation.md:83-87` und `releasing.md:196-197` einheitlich
  als „ausdrücklich gesperrt“ beschrieben und gilt nicht als intakt. Das stimmt mit Scry, Castellan und Cavea
  überein.
- **Workflow-Ausdrücke** sind gültig.
  - `${{ github.ref == 'refs/heads/dev' && secrets.X || '' }}` steht in `jobs.package.secrets` eines Aufrufs eines
    wiederverwendbaren Workflows. Dort sind die Kontexte `github` und `secrets` erlaubt.
  - Ohne Secret oder auf einem anderen Branch ergibt der Ausdruck `''`. Damit ist `SIGNING` in `package.yml:73`
    `false`, und der Testbuild warnt (`package.yml:144`, Text angepasst).
  - YAML aller vier Workflows habe ich geparst.

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Doku: Vollständigkeit & Genauigkeit | 30 % | 8.9 | **Behoben:** <ul><li>N2: Der Modulkommentar des Updaters ist richtig (`updater.rs:23-26`, „does not check“).</li><li>N3: Der SmartScreen-Satz ist geteilt und korrekt (`installation.md:70-75`).</li><li>`NotTrusted` ist richtig erklärt.</li><li>Der Zeilenumbruch „The status / is“ ist weg.</li><li>`releasing.md` nennt den CI-Check.</li></ul>**Abzüge:** <ul><li>P7v11-N2: Dass nur Testbuilds von `dev` signiert werden, steht nur in Kommentaren. Das Restrisiko von N1 (Repo-Secrets, die jeder Workflow eines Branches liest) nennt `releasing.md` nicht, obwohl N1 genau das verlangte.</li></ul> |
| CI-Qualität | 20 % | 9.2 | **Stark:** <ul><li>Der neue Job `signing` (`ci.yml:53-63`) läuft auf jedem PR.</li><li>`check-signing.sh` prüft ohne festen Fingerabdruck: Subject, EKU, Fingerabdruck in beiden Dokumenten, keine fremde 40-stellige Kennung, Secret-Ausdrücke beider Aufrufer, kein `secrets: inherit`, keine `WINDOWS_CERT_`-Reste.</li><li>Ohne `openssl` gibt es einen `::notice::` statt eines Fehlers.</li><li>Das Skript ist als ausführbar eingecheckt (`100755`).</li></ul>**Abzüge:** <ul><li>Der Check akzeptiert in den Aufrufern jede Bedingung vor `&&`. Er sichert die Namen, nicht die Branch-Bindung.</li><li>`actionlint` war hier nicht verfügbar.</li></ul> |
| Release/Paketierung | 20 % | 9.1 | **Behoben:** <ul><li>`NotTrusted` scheitert jetzt.</li><li>Die Meldung beim Öffnen des PFX nennt die Ursache (`sign.ps1:54`). Die Meldung einer `CryptographicException` enthält kein Passwort.</li></ul>**Abzüge:** <ul><li>Weiter kein Lauf auf Windows.</li><li>Die offenen Punkte P7v8-N2 bis N4 bleiben.</li></ul> |
| Enterprise-Readiness | 15 % | 8.7 | **Besser:** <ul><li>Ein Testbuild von Hand auf einem fremden Branch bleibt unsigniert.</li></ul>**Abzüge:** <ul><li>P7v11-N1: Derselbe Zweck lässt sich über *Release → Run workflow* auf einem beliebigen Branch erreichen (`release.yml:12,27,62-68`), ohne eine Datei zu ändern.</li><li>Die Environment fehlt weiter (Sache des Auftraggebers).</li></ul> |
| Migration von komorebi | 5 % | 9.0 | Unberührt. |
| Konsistenz & Feinschliff | 10 % | 8.9 | **Positiv:** <ul><li>Ein gezielter Commit, dessen Nachricht jeden Befund nennt.</li><li>`Co-Authored-By` ohne Modellnamen.</li><li>Bericht und README-Eintrag sind vorhanden.</li></ul>**Abzüge:** <ul><li>Das mitgelieferte `review-tests/phase-7-attempt-10.sh` scheitert jetzt an `testbuild.yml` (Hinweis unten).</li><li>`releasing.md:197` ist eine überlange Zeile.</li></ul> |

**Rechnung:** 0.30·8.9 + 0.20·9.2 + 0.20·9.1 + 0.15·8.7 + 0.05·9.0 + 0.10·8.9
= 2.670 + 1.840 + 1.820 + 1.305 + 0.450 + 0.890 = **8.975 ≈ 9.0**

## Status der früheren Befunde

| Befund | Status | Beleg |
|---|---|---|
| P7v10-N1 Signierschlüssel ohne Environment oder Branch-Beschränkung | **teilweise behoben** | `testbuild.yml:26-29` reicht die Secrets nur auf `refs/heads/dev` weiter. Dass die Environment beim Auftraggeber liegt, ist vertretbar begründet (`docs/reviews/README.md`, „Offene Punkte“). Offen: Der Probelauf von *Release* auf jedem Branch signiert (P7v11-N1), und `releasing.md` erwähnt beides nicht (P7v11-N2). |
| P7v10-N2 veralteter Updater-Kommentar | **behoben** | `crates/daemon/src/updater.rs:23-26`. Nur Kommentar, kein Rust-Code geändert. |
| P7v10-N3 SmartScreen-Aussage | **behoben** | `docs/installation.md:70-75`: Die UAC-Abfrage hängt am lokalen Vertrauen, SmartScreen an der Reputation. |
| P7v10-N4 `UnknownError` als Sammelstatus | **teilweise behoben, Rest vertretbar begründet** | `sign.ps1:81-88`: `NotTrusted` scheitert. Ohne Kettenprüfung bleibt `UnknownError` ein Sammelstatus. Die übrigen Ursachen sind durch Fingerabdruck, `HashMismatch` und Zeitstempelpflicht weitgehend abgedeckt. |
| P7v10-N5 kein Test vor dem Merge | **behoben** | `.github/scripts/check-signing.sh`, `ci.yml:53-63`. Grün, Gegenproben rot. |
| P7v8-N2 bis N5 | unverändert offen, nicht Gegenstand | – |

## Gefundene Probleme

### Kritisch
Keine gefunden.

### Hoch
Keine gefunden.

### Mittel
Keine gefunden.

### Niedrig

- **P7v11-N1: Der Probelauf von *Release* signiert jeden Branch.**
  - Fundstellen: `.github/workflows/release.yml:12,27,62-68`, `docs/releasing.md:143-146`.
  - *Release* lässt sich von Hand „on any branch or tag“ als Probelauf starten. Der Aufruf von `package.yml`
    reicht dabei beide Secrets ohne Bedingung weiter (`channel: release`).
  - `package.yml:86-92` verlangt im Kanal `release` sogar die Signatur. Ein Probelauf auf einem fremden Branch
    wird also mit dem Latinum-Schlüssel signiert und als Artefakt abgelegt.
  - Die neue Sperre im Testbuild (N1) lässt sich damit ohne Änderung einer Datei umgehen. Der Kommentar „one
    started by hand from another branch is not [signed]“ verspricht mehr, als das Repository hält.
  - **Behebung:**
    - Die Secrets nur bei `github.event_name == 'push'` oder für `refs/heads/main` bzw. `refs/tags/v*`
      weiterreichen.
    - Für den Probelauf in `package.yml` eine Eingabe vorsehen, die ihn unsigniert erlaubt (wie in Cavea, wo der
      Probelauf nie signiert).
    - Oder den Probelauf auf `main` beschränken.
- **P7v11-N2: Die Doku nennt weder die Bindung an `dev` noch das Restrisiko.**
  - Fundstellen: `docs/releasing.md:55` (Testbuild „can be started by hand on any branch“), `:201-202` („signs in
    both channels when both secrets exist“).
  - Dass ein Testbuild außerhalb von `dev` unsigniert bleibt, steht nur in `testbuild.yml:26` und in der Warnung
    `package.yml:144`.
  - Das Restrisiko aus N1 fehlt ebenfalls: Repository-Secrets ohne Environment, die ein Workflow eines beliebigen
    Branches des Repositorys lesen kann.
  - **Behebung:** Je einen Satz in „Test builds“ und „Code signing“ ergänzen, dazu den Hinweis, dass eine
    Environment `signing` mit Branch-Regel (`dev`, `main`, `v*`) die eigentliche Grenze wäre.

### Hinweise (kein Befund)

- `review-tests/phase-7-attempt-10.sh:21-24` erwartet noch `LATINUM_SIGN_PFX_BASE64: ${{ secrets.… }}`. Auf
  `5692d03` endet es deshalb mit `FAILED`. Die Prüfung ist in `check-signing.sh` aufgegangen, das alte Skript läuft
  in keiner Suite. Für den nächsten Leser wäre ein Satz im README oder das Entfernen beim nächsten Nachtrag
  sinnvoll.
- `sign.ps1:54` hängt jetzt `$_.Exception.Message` an. Das ist unbedenklich: Die Meldung einer
  `CryptographicException` beim Öffnen eines PFX enthält kein Passwort. Damit ist auch der Hinweis aus Versuch 10
  erledigt.

## Testlauf

- `bash .github/scripts/check-signing.sh` im Worktree `5692d03`: `OK`.
- Drei Gegenproben mit vorübergehender Änderung im Worktree, danach zurückgesetzt: jeweils rot mit passender
  `::error::`-Zeile.
- `bash review-tests/phase-7-attempt-10.sh`: `FAILED` (veraltet, siehe Hinweis).
- YAML von `ci.yml`, `testbuild.yml`, `package.yml` und `release.yml` mit PyYAML geparst: gültig.
- `git grep NotTrusted`: nur noch die Erklärung „explicitly distrusted/blocked“ in `sign.ps1` und
  `installation.md`.
- **Nicht ausgeführt:** kein `pwsh`, kein Windows, kein `actionlint`. `cargo` ist entfallen, weil im Rust-Code nur
  ein Doc-Kommentar geändert ist.

## Was für 8.5 fehlt

Nichts; die Schwelle ist erreicht. Zu beheben bleiben P7v11-N1 und P7v11-N2 (beide Niedrig), dazu der Rest von
P7v10-N1 (Environment, Einstellung des Auftraggebers) und weiter P7v8-N2 bis N5.

Schulnote (1–6): 2 – Die Befunde N2, N3 und N5 sind sauber behoben, `NotTrusted` ist überall richtig behandelt; die
Branch-Bindung des Schlüssels bleibt über den Probelauf von Release umgehbar und ist nicht dokumentiert.
