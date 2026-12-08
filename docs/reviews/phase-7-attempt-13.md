# Review Phase 7 – Dokumentation, CI, Release und Paketierung (Versuch 13, Nachprüfung: P7v12-N1 und N2, PR #30)
**Note: 9.3 / 10** — **BESTANDEN** (Schwelle 8.5)

Reviewer: unabhängiger Review-Agent, Reasoning high.

## Gegenstand und geprüfter Stand

Geprüft wurde der Commit `1f3d1e3` („Signing: findings of phase 7 attempt 12 (9.1) fixed“) auf dem Branch
`claude/project-thread-qeksid`, dazu der Gesamtdiff `git diff origin/dev...HEAD`. Der Commit ändert vier Dateien:
`.github/workflows/release.yml`, `package.yml` (nur die Fehlermeldung), `.github/scripts/check-signing.sh` und
`docs/releasing.md`. Ganz gelesen habe ich `release.yml` und `cmd_check_release` in `.github/scripts/release.sh`. Am
Produktcode habe ich nichts geändert.

Kriterien, Gewichte und Strenge sind die von Versuch 10 bis 12.

### Zusammenfassung

- **P7v12-N1 ist behoben, die Tag-Lücke ist zu.** Die Sperre in `release.yml:72-73` lautet jetzt
  `(github.ref == 'refs/heads/main' || needs.check.outputs.publish == 'true')`.
  - `check-release` gibt `publish=true` nur bei einem **Push** aus (`release.sh:181-230`): auf `main` ohne
    vorhandenes Tag, oder für ein gepushtes Tag, das zur Version passt, auf `main` liegt (`merge-base
    --is-ancestor`, `:202-204`) und noch kein Release hat.
  - Ein Lauf von Hand ergibt immer `publish=false` (`:190-194`). Auf einem Tag bekommt er also `''`, `SIGNING` wird
    `false`, und der Kanal `release` bricht in `package.yml:87-92` vor dem Bau ab.
- **Die legitimen Wege bleiben intakt:**

  | Lauf | `github.ref` | `publish` | Secrets | Ergebnis |
  |---|---|---|---|---|
  | Push auf `main`, neue Version | `refs/heads/main` | `true` | ja | signiert, veröffentlicht |
  | Push auf `main`, Version schon getaggt | `refs/heads/main` | `false` | – | `package` übersprungen (`:64`) |
  | Tag gepusht, auf `main`, ohne Release | `refs/tags/v…` | `true` | ja | signiert, veröffentlicht |
  | Tag gepusht, nicht auf `main` | `refs/tags/v…` | – | – | `check` scheitert, `package` läuft nicht |
  | Tag gepusht, Release vorhanden | `refs/tags/v…` | `false` | – | `package` übersprungen |
  | Von Hand auf `main` | `refs/heads/main` | `false` | ja | Probelauf signiert, Artefakt |
  | Von Hand auf Tag oder anderem Branch | sonst | `false` | `''` | Abbruch an der Signierprüfung |
  | Push auf `dev` (`testbuild.yml`, unverändert) | `refs/heads/dev` | – | ja | Testbuild signiert |

- **Ausdruck gültig:** Im Block `jobs.<id>.secrets` eines Aufrufs eines wiederverwendbaren Workflows ist der Kontext
  `needs` erlaubt, und `package` hat `needs: check` (`:62`). `&&` bindet stärker als `||`, die Klammer ist gesetzt.
- **`check-signing.sh`** prüft die neue Sperre (`:35`). Fremde Workflows sucht es jetzt ohne Groß-/Kleinschreibung,
  auch in der Index-Schreibweise und mit `toJSON(secrets)` (`:45-47`). Damit sind die drei Grenzen aus Versuch 12
  geschlossen.
- **P7v12-N2 ist behoben:** „Test builds“ nennt die Bindung an `dev` (`releasing.md:55-56`), und vor „Renewing the
  certificate“ steht die Leerzeile (`:215`). Der Kopfkommentar von `release.yml`, der Kommentar an den Secrets, die
  Meldung in `package.yml:91`, `releasing.md:144-149` und `:207-214` sind auf die neue Regel umgestellt und stimmen
  mit dem Verhalten überein.

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Doku: Vollständigkeit & Genauigkeit | 30 % | 9.2 | **Stark:** <ul><li>Probelauf nur auf `main`, auf einem Tag oder einem anderen Branch Abbruch (`releasing.md:144-149`).</li><li>Bindung an `main` und an ein Release, das `check-release` veröffentlicht, mit Grenze und Kosten (`:207-214`).</li><li>„Test builds“ nennt die Bindung an `dev` (`:55-56`).</li></ul>**Abzüge:** <ul><li>Der Zeilenumbruch in `:56` endet nach „It“; in der Ausgabe unsichtbar, im Quelltext unschön (Hinweis).</li></ul> |
| CI-Qualität | 20 % | 9.4 | **Stark:** <ul><li>Der Check sichert die neue Sperre genau, sucht fremde Workflows breiter (`-i`, Index-Schreibweise, `toJSON(secrets)`) und fängt alle 14 Gegenproben, die er fangen soll.</li></ul>**Abzüge:** <ul><li>Die Zählprüfung in den erlaubten Aufrufern (`:41`) unterscheidet Groß-/Kleinschreibung und kennt `toJSON(secrets)` nicht (Hinweis unten).</li><li>`actionlint` war hier nicht verfügbar.</li></ul> |
| Release/Paketierung | 20 % | 9.3 | **Stark:** <ul><li>Kein legitimer Weg ist gebrochen (Tabelle oben). Ein falsch gestarteter Probelauf scheitert früh und mit klarer Meldung.</li></ul>**Abzüge:** <ul><li>Weiter kein Lauf auf Windows möglich; P7v8-N2 bis N4 bleiben.</li></ul> |
| Enterprise-Readiness | 15 % | 9.3 | **Besser:** <ul><li>Der Schlüssel ist jetzt an genau die Läufe gebunden, die `check-release` als Veröffentlichung von `main` zulässt, plus den Probelauf auf `main`. Die Tag-Lücke ist geschlossen.</li><li>Die bewusste Grenze (versehentlicher Lauf, kein absichtlich geänderter Workflow) ist benannt.</li></ul> |
| Migration von komorebi | 5 % | 9.0 | Unberührt. |
| Konsistenz & Feinschliff | 10 % | 9.1 | **Positiv:** <ul><li>Gleiche Lösung wie in Scry (Sperre über die Ausgabe `publish` des Plans), gleiche Wortwahl in Kommentaren, Fehlermeldung und Doku.</li><li>Ein gezielter Commit, keine internen Adressen.</li></ul>**Abzüge:** <ul><li>`review-tests/phase-7-attempt-12.sh` erwartet noch den alten Ausdruck (Hinweis).</li></ul> |

**Rechnung:** 0.30·9.2 + 0.20·9.4 + 0.20·9.3 + 0.15·9.3 + 0.05·9.0 + 0.10·9.1
= 2.760 + 1.880 + 1.860 + 1.395 + 0.450 + 0.910 = **9.255 ≈ 9.3**

## Status der früheren Befunde

| Befund | Status | Beleg |
|---|---|---|
| P7v12-N1 Probelauf von Hand auf einem Versions-Tag außerhalb von `main` bekommt die Secrets | **behoben** | `release.yml:72-73` (Sperre über `needs.check.outputs.publish`); `release.sh:190-194` (von Hand immer `publish=false`) und `:196-221` (Push eines Tags: Lage auf `main`). Gegenprobe „Sperre zurück auf `startsWith(github.ref, 'refs/tags/v')`“ wird gefangen. |
| P7v12-N2 Zwei Kleinigkeiten in `releasing.md` | **behoben** | `releasing.md:55-56`, Leerzeile `:215`. |
| Hinweis aus Versuch 12: `toJSON(secrets)`, Index-Schreibweise, Kleinschreibung in fremden Workflows | **erledigt** | `check-signing.sh:45-47`; alle drei Gegenproben werden gefangen. |
| P7v11-N1, P7v11-N2 | behoben (Versuch 12) | – |
| P7v8-N2 bis N5 | unverändert offen, nicht Gegenstand | – |

## Gefundene Probleme

### Kritisch
Keine gefunden.

### Hoch
Keine gefunden.

### Mittel
Keine gefunden.

### Niedrig
Keine gefunden.

### Hinweise (kein Befund)

- **Zweite Lesestelle in einem erlaubten Aufrufer:** `check-signing.sh:41` zählt in `release.yml` und
  `testbuild.yml` nur `secrets.<NAME>` in genau dieser Schreibweise. Die breite Suche aus `:46` gilt nur für die
  anderen Workflows; `package.yml` ist ganz ausgenommen.
  - Ein zweiter Job in `release.yml` mit `secrets.latinum_sign_password` oder `${{ toJSON(secrets) }}` bleibt grün
    (Gegenproben in `review-tests/phase-7-attempt-13.sh`).
  - Das liegt außerhalb des erklärten Bedrohungsmodells. Billig wäre, in den drei erlaubten Dateien zusätzlich
    `toJSON(secrets)` zu verbieten und die Zählung mit `grep -ci` zu machen.
- `docs/releasing.md:55-56`: Der neue Halbsatz ist eingefügt, ohne den Absatz neu umzubrechen; die Zeile 56 endet
  nach „It“.
- `review-tests/phase-7-attempt-12.sh` erwartet noch den Ausdruck aus Versuch 12 und meldet gegen den neuen Stand
  falsche „MISSED“. `review-tests/phase-7-attempt-13.sh` ersetzt ihn; seine Prüfungen leben in
  `.github/scripts/check-signing.sh` weiter.

## Testlauf

- `bash .github/scripts/check-signing.sh` auf `1f3d1e3`: `OK`.
- `bash review-tests/phase-7-attempt-13.sh` (neu). Das Skript klont den aktuellen Commit in ein temporäres
  Verzeichnis und ändert dort je eine Datei; das Repository bleibt unberührt.
  - Unveränderter Klon: grün.
  - Gefangen:
    - Sperre entfernt;
    - `&&` nach der Sperre zu `||`;
    - Sperre um `workflow_dispatch` erweitert;
    - Sperre zurück auf die Tag-Regel aus Versuch 12;
    - `publish != 'false'` statt `== 'true'`;
    - Testbuild-Sperre auf einen anderen Branch;
    - zweite Lesestelle in `release.yml`;
    - neue Workflows `other.yml` und `other.yaml`;
    - Index-Schreibweise, Kleinschreibung und `toJSON(secrets)` in einem fremden Workflow.
  - Nicht gefangen (Hinweis oben): Kleinschreibung oder `toJSON(secrets)` in einem zweiten Job von `release.yml`.
- YAML von `release.yml`, `package.yml` und `testbuild.yml` mit PyYAML geparst: gültig.
- CI auf GitHub für `1f3d1e3`: „Signing certificate and docs“ (führt `check-signing.sh` aus), „Format“ und „QMK
  firmware module“ grün. Windows, Linux, MSRV und `cargo deny` waren beim Schreiben noch in Arbeit oder in der
  Warteschlange; Rust-Code ist nicht geändert.
- **Nicht ausgeführt:** kein Windows, kein `actionlint`, kein `cargo` (kein Rust-Code geändert).

## Was für 8.5 fehlt

Nichts; die Schwelle ist erreicht. Keine Punkte offen für 8.5. Empfohlen bleiben P7v8-N2 bis N5 und, wenn
gewünscht, die billige Erweiterung der Zählprüfung aus dem ersten Hinweis.

Schulnote (1–6): 1 – Die Tag-Lücke ist geschlossen: Die Secrets gehen nur noch an `main` und an ein Release, das
`check-release` veröffentlicht, alle legitimen Wege funktionieren, und `check-signing.sh` fängt jetzt auch fremde
Workflows in anderer Schreibweise. Offen sind nur Hinweise außerhalb des Bedrohungsmodells.
