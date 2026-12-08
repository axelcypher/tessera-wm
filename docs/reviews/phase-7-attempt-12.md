# Review Phase 7 – Dokumentation, CI, Release und Paketierung (Versuch 12, Nachtrag: Signier-Secrets nur auf `main` und Versions-Tags, PR #30)
**Note: 9.1 / 10** — **BESTANDEN** (Schwelle 8.5)

Reviewer: unabhängiger Review-Agent, Reasoning high.

## Gegenstand und geprüfter Stand

Geprüft wurde der Commit `c103c01` („Signing: pass the secrets only on main and version tags“) auf dem Branch
`claude/project-thread-qeksid` gegen `origin/dev`, Diff `git diff origin/dev...HEAD`: vier Dateien
(`.github/workflows/release.yml`, `package.yml` (nur die Fehlermeldung), `.github/scripts/check-signing.sh`,
`docs/releasing.md`). Ganz gelesen habe ich dazu `release.yml`, `testbuild.yml`, den Kopf von `package.yml` und
`cmd_check_release` in `.github/scripts/release.sh`. Am Produktcode habe ich nichts geändert.

Kriterien, Gewichte und Strenge sind die von Versuch 10 und 11.

### Zusammenfassung

- **P7v11-N1 ist im Kern behoben.** `release.yml:71-72` reicht beide Secrets nur noch bei
  `(github.ref == 'refs/heads/main' || startsWith(github.ref, 'refs/tags/v'))` an `package.yml` weiter. Ein Probelauf
  von Hand auf einem anderen Branch bekommt `''`, `SIGNING` wird `false`, und der Kanal `release` bricht in
  `package.yml:86-92` vor dem Bau ab. Die Meldung nennt jetzt die Sperre.
- **Die legitimen Wege bleiben intakt:**
  - Push auf `dev`: `testbuild.yml` (unverändert, Sperre auf `refs/heads/dev`) signiert.
  - Push auf `main`: `github.ref` ist `refs/heads/main`, der Release-Bau signiert.
  - Gepushtes Tag `v*`: `check-release` prüft Version und Lage auf `main` (`release.sh:196-204`); scheitert das,
    läuft `package` wegen `needs: check` gar nicht und sieht die Secrets nie.
  - Probelauf von Hand auf `main`: signiert, wie die Doku sagt.
- **Workflow-Ausdrücke** sind gültig. Im Block `jobs.<id>.secrets` eines Aufrufs eines wiederverwendbaren Workflows
  sind die Kontexte `github` und `secrets` erlaubt. `&&` bindet stärker als `||`; die Klammer um die beiden
  Ref-Bedingungen ist nötig und gesetzt. Fehlt das Secret oder greift die Sperre nicht, ist das Ergebnis `''`.
- **`check-signing.sh`** prüft jetzt den genauen Ausdruck mit der Sperre je Aufrufer, dass jedes Secret in seiner
  Datei genau einmal gelesen wird, und dass kein anderer Workflow `secrets.LATINUM_SIGN_` liest. Grün auf `c103c01`;
  sieben Gegenproben werden gefangen (siehe Testlauf).
- **P7v11-N2 ist behoben:** `releasing.md:205-211` nennt die Bindung (`dev` bzw. `main` und `v*`), das Verhalten auf
  anderen Branches, die fehlende Umgebung im kostenlosen Tarif und die bewusste Grenze.
- Neu (Niedrig): Ein Probelauf von Hand **auf einem Versions-Tag, das nicht auf `main` liegt**, bekommt die Secrets
  (P7v12-N1). Dazu Politur in der Doku (P7v12-N2).

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Doku: Vollständigkeit & Genauigkeit | 30 % | 9.0 | **Stark:** <ul><li>`releasing.md:143-147` (Probelauf nur auf `main` oder einem Tag, sonst Abbruch) und `:205-211` (Bindung, Grenze, Kosten) stimmen mit dem Verhalten überein.</li><li>Kommentare in `release.yml:12-13` und `:67-69` sind nachgezogen.</li></ul>**Abzüge:** <ul><li>„a pushed tag must be on `main`“ gilt nur für gepushte Tags, nicht für den Probelauf auf einem Tag (P7v12-N1).</li><li>P7v12-N2: „Test builds“ (`:55`) sagt weiter nur „any branch“; „Renewing the certificate …“ (`:212`) klebt ohne Leerzeile am neuen Absatz.</li></ul> |
| CI-Qualität | 20 % | 9.3 | **Stark:** <ul><li>Der Check sichert jetzt die Sperre selbst, nicht nur die Namen (Abzug aus Versuch 11 erledigt).</li><li>Zählprüfung je Datei und Suche über alle Dateien in `.github/workflows` (auch `.yaml`).</li><li>Läuft im Job `signing` jedes PRs (`ci.yml:53-63`).</li></ul>**Abzüge:** <ul><li>Nur die Schreibweise `secrets.LATINUM_SIGN_` wird erkannt; `toJSON(secrets)`, `secrets['…']` oder Kleinschreibung nicht (Hinweis unten, außerhalb des Bedrohungsmodells).</li><li>`actionlint` war hier nicht verfügbar.</li></ul> |
| Release/Paketierung | 20 % | 9.1 | **Stark:** <ul><li>Kein legitimer Weg ist gebrochen; ein falsch gestarteter Probelauf scheitert früh und mit klarer Meldung (`package.yml:91`).</li></ul>**Abzüge:** <ul><li>Weiter kein Lauf auf Windows möglich; P7v8-N2 bis N4 bleiben.</li></ul> |
| Enterprise-Readiness | 15 % | 9.0 | **Besser:** <ul><li>Der Schlüssel ist für Läufe von Hand an `main` und Tags gebunden; die Grenze (versehentlich, nicht absichtlich) ist offen benannt.</li></ul>**Abzüge:** <ul><li>P7v12-N1: Lage des Tags wird beim Probelauf nicht geprüft.</li></ul> |
| Migration von komorebi | 5 % | 9.0 | Unberührt. |
| Konsistenz & Feinschliff | 10 % | 9.0 | **Positiv:** <ul><li>Gleiche Sperre wie in Scry und Cavea, gleiche Wortwahl in der Doku.</li><li>Ein gezielter Commit, `Co-Authored-By` ohne Modellnamen, keine internen Adressen.</li></ul>**Abzüge:** <ul><li>Absatzgrenze in `releasing.md:211-212`.</li></ul> |

**Rechnung:** 0.30·9.0 + 0.20·9.3 + 0.20·9.1 + 0.15·9.0 + 0.05·9.0 + 0.10·9.0
= 2.700 + 1.860 + 1.820 + 1.350 + 0.450 + 0.900 = **9.08 ≈ 9.1**

## Status der früheren Befunde

| Befund | Status | Beleg |
|---|---|---|
| P7v11-N1 Probelauf von *Release* signiert jeden Branch | **behoben, Rest siehe P7v12-N1** | `release.yml:71-72`; auf einem anderen Branch bricht der Probelauf in `package.yml:86-92` ab. Offen nur der Probelauf auf einem Tag außerhalb von `main`. |
| P7v11-N2 Doku nennt Bindung und Restrisiko nicht | **behoben** | `releasing.md:143-147`, `:205-211`. Kleiner Rest in „Test builds“ (P7v12-N2). |
| P7v10-N1 Environment mit Branch-Regel | **ersetzt durch Sperre im Workflow (Entscheidung des Auftraggebers, keine Kosten)** | Grenze in `releasing.md:208-211` dokumentiert. |
| P7v8-N2 bis N5 | unverändert offen, nicht Gegenstand | – |

## Gefundene Probleme

### Kritisch
Keine gefunden.

### Hoch
Keine gefunden.

### Mittel
Keine gefunden.

### Niedrig

- **P7v12-N1: Ein Probelauf von Hand auf einem Versions-Tag außerhalb von `main` bekommt die Secrets.**
  - Fundstellen: `.github/scripts/release.sh:190-194`, `.github/workflows/release.yml:67-72`,
    `docs/releasing.md:143`, `:206`.
  - `check-release` kehrt bei `workflow_dispatch` sofort mit `publish=false` zurück und prüft die Lage eines Tags nur
    für `push` (`release.sh:196-204`). Startet man *Release* von Hand auf einem Tag `v…`, das versehentlich auf einem
    Feature-Commit liegt (der Push dieses Tags ist zuvor rot geworden, das Tag bleibt aber stehen), ist
    `startsWith(github.ref, 'refs/tags/v')` wahr, und der Probelauf signiert fremden Code als Artefakt.
  - Der Kommentar „release.sh checks that a pushed tag is on main“ stimmt, deckt diesen Weg aber nicht ab.
  - **Behebung:** In `cmd_check_release` vor dem frühen `return` bei `workflow_dispatch` und `GITHUB_REF_TYPE == tag`
    dieselbe `merge-base --is-ancestor`-Prüfung gegen `origin/main` ausführen (Castellan macht das über den Job
    `check`, der auch bei einem Lauf von Hand auf einem Tag läuft).
- **P7v12-N2: Zwei Kleinigkeiten in `releasing.md`.**
  - `:55`: „*Testbuild* can be started by hand on any branch“ – ein Halbsatz „(unsigned outside `dev`, see Code
    signing)“ würde P7v11-N2 auch an dieser Stelle schließen.
  - `:211-212`: Ohne Leerzeile wird „Renewing the certificate …“ Teil des neuen Absatzes über die Sperre.

### Hinweise (kein Befund)

- `check-signing.sh:45-47` erkennt nur `secrets.LATINUM_SIGN_` in dieser Schreibweise. Ein Workflow mit
  `${{ toJSON(secrets) }}`, `secrets['LATINUM_SIGN_PASSWORD']` oder `secrets.latinum_sign_password` (GitHub
  unterscheidet bei Secret-Namen keine Groß-/Kleinschreibung) bleibt unbemerkt. Das liegt außerhalb des erklärten
  Bedrohungsmodells (versehentlicher Lauf); eine zusätzliche Suche nach `toJSON(secrets)` und `-i` wären billig.
- `review-tests/phase-7-attempt-10.sh` erwartet weiter den alten Ausdruck (Hinweis aus Versuch 11, unverändert).

## Testlauf

- `bash .github/scripts/check-signing.sh` auf `c103c01`: `OK`.
- `bash review-tests/phase-7-attempt-12.sh` (neu; klont den aktuellen Commit in ein temporäres Verzeichnis, ändert
  dort je eine Datei, das Repository bleibt unberührt):
  - unveränderter Klon: grün;
  - gefangen: Sperre entfernt (alter Ausdruck), `&&` nach der Sperre zu `||`, Sperre um `workflow_dispatch`
    erweitert, Testbuild-Sperre auf einen anderen Branch, zweite Lesestelle in `release.yml`, neuer Workflow
    `other.yml` und `other.yaml` mit `secrets.LATINUM_SIGN_PASSWORD`;
  - nicht gefangen (Grenze, siehe Hinweis): Index-Schreibweise, Kleinschreibung, `toJSON(secrets)`.
- YAML von `release.yml`, `package.yml` und `testbuild.yml` mit PyYAML geparst: gültig.
- CI des PR: beim Schreiben noch in der Warteschlange (Job „Signing certificate and docs“ queued); lokal grün.
- **Nicht ausgeführt:** kein Windows, kein `actionlint`, kein `cargo` (kein Rust-Code geändert).

## Was für 8.5 fehlt

Nichts; die Schwelle ist erreicht. Keine Punkte offen für 8.5. Empfohlen: P7v12-N1 (Lage des Tags auch beim
Probelauf prüfen) und P7v12-N2 (zwei Sätze in `releasing.md`), weiter P7v8-N2 bis N5.

Schulnote (1–6): 2 – Die Sperre ist korrekt, die legitimen Wege funktionieren und `check-signing.sh` fängt das
Entfernen der Sperre und fremde Workflows; offen bleibt nur der Probelauf auf einem Tag, das nicht auf `main` liegt.
