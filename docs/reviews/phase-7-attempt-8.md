# Review Phase 7 – Dokumentation, CI, Release und Paketierung (Versuch 8, Nachtrag: Release-Ablauf dev → main, PR #19)
**Note: 8.7 / 10** — **BESTANDEN** (Schwelle 8.5)

## Gegenstand und geprüfter Stand

Geprüft wurde der Pull Request #19, Branch `claude/project-thread-oweh9q` auf `b988127`, gegen
`origin/dev` (eigener Worktree, Diff `git diff origin/dev...b988127`, ein Commit). Maßstab ist die
verbindliche Vorgabe „Einheitlicher Ablauf dev → main“ vom 28.11.2026, Abschnitte 2 bis 5.

Der Commit enthält:

- **Neu:** `.github/scripts/release.sh` mit den Befehlen `info <test|release>`, `check-pr` und
  `check-release`. Es liefert Version, Buildnummer und Dateinamen und enthält die
  Release-Prüfungen.
- **Neu:** `.github/workflows/package.yml`, ein wiederverwendbarer Workflow für Bauen und Packen
  mit den Kanälen `test` und `release`.
- **Neu:** `.github/workflows/testbuild.yml` für jeden Push auf `dev` und Starts von Hand.
- **Umgebaut:** `release.yml` (Push auf `main`, Tag von Hand, Probelauf von Hand) mit den Jobs
  `check`, `package`, `attest` und `publish`.
- **`ci.yml`:** neuer Job `release-check` für Pull Requests nach `main`.
- **Doku:** `docs/releasing.md`, `CLAUDE.md`, `HANDOFF.md` und `CHANGELOG.md`.
- **Kommentare:** in `crates/build/src/lib.rs` und `packaging/wix/Tessera.wxs`.

Die sichtbare Anzeige „X.Y.Z (build N)“ kommt mit PR #17 und gehört nicht zum Umfang. Geprüft ist
aber, ob die Workflows die Buildnummer so liefern, wie #17 sie liest. Kriterien, Gewichte und
Strenge sind die der Phase-7-Berichte. Am Produktcode habe ich nichts geändert. Mein Test liegt
in `review-tests/phase-7-attempt-8-release.sh` (nicht committet).

### Zusammenfassung

- **Die Workflows erfüllen Abschnitt 3 der Vorgabe:**
  - CI-Auslöser.
  - Release-Prüfung nur für Pull Requests nach `main`, sonst übersprungen.
  - Testbuild auf `dev` und von Hand: 14 Tage Artefakt, Kopie auf helen, Hinweis bei fehlendem
    Ordner.
  - Release auf `main`: Tag vorhanden → Hinweis, sonst testen, bauen, packen, taggen,
    veröffentlichen, Vorabversion bei Suffix.
  - Der Tag von Hand und der Probelauf bleiben möglich.
  - Dependabot zielt schon auf `dev`.
  - Runner-Auswahl über `vars.CI_RUNNER` wie bisher, `fetch-depth: 0` überall, wo gezählt oder
    verglichen wird.
- **Buildnummer nach Abschnitt 2:**
  - `git rev-list --count`, bei einem Merge-Commit auf `main` (auch Tag oder Probelauf auf
    `main`) über `HEAD^2`.
  - Grenze 65535, Abbruch bei flacher Kopie.
  - Gesetzt als `TESSERA_BUILD_NUMBER` über `$GITHUB_ENV` vor `cargo test` und `cargo build`.
    Genau diese Variable liest PR #17 zur Übersetzungszeit (`option_env!` in
    `crates/common/src/lib.rs`). Die Schnittstelle passt.
- **Durchgespielt** in Wegwerf-Repositorys mit künstlichen Commits, Tags, einem Bare-Origin und
  einer lokalen Attrappe der GitHub-API: 49 von 49 Fällen grün. `actionlint` 1.7.7 (mit
  `shellcheck` 0.11.0) und `shellcheck -s bash` laufen ohne Meldung.
- **Lücken:**
  - **Mittel:** Abschnitt 5.3 der Vorgabe ist nicht umgesetzt. Oberfläche, Schema und
    Konfigurationsdoku versprechen weiter „test builds“ über den Kanal `prerelease` und
    widersprechen damit der neuen `releasing.md`.
  - **Niedrig:** fünf Befunde, siehe unten.

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Doku: Vollständigkeit & Genauigkeit | 30 % | 8.4 | **Stark:** <ul><li>`releasing.md` übernimmt die Release-Regel vollständig und richtig übersetzt: Voraussetzungen, Anlässe, „bestätigt“, Versionswahl, Ablauf, Hotfixes.</li><li>Dazu Branches, Buildnummer mit `HEAD^2` und Testbuilds mit Dateinamen und Buildordner.</li><li>Den Release-Lauf, die beiden Wege von Hand und `--source-ref refs/heads/main` für die Attestierung beschreibt sie genau so, wie der Code arbeitet.</li><li>`CLAUDE.md` passt den bestehenden Abschnitt an, wie die Vorgabe es verlangt: Claude merged den Release-PR. `HANDOFF.md` und `CHANGELOG.md` (*Unreleased*) sind gepflegt.</li></ul>**Abzüge:** <ul><li>P7v8-M1: Updater-Texte versprechen Testbuilds.</li><li>P7v8-N1: Die Versionstabelle nennt noch die Laufnummer.</li><li>P7v8-N2: `installation.md` prüft die Attestierung gegen das Tag, die automatischen Releases haben aber `refs/heads/main`.</li><li>Kein Wort zur Wiederaufnahme nach einem abgebrochenen `publish` (P7v8-N3).</li></ul> |
| CI-Qualität | 20 % | 9.0 | **Stark:** <ul><li>Aus `actionlint` und `shellcheck` keine Meldung.</li><li>Rechte minimal und je Job (`contents: write` nur in `publish`, OIDC nur in `attest`).</li><li>`head_ref` und Repo kommen über `env`, nicht in den Skripttext.</li><li>`release-check` läuft nur für `pull_request` mit Basis `main` und prüft Quelle `dev` aus demselben Repository, Version, `Cargo.lock`, SemVer größer als jedes Tag `v*`, Tag noch nicht vorhanden und `## [X.Y.Z]`.</li><li>Nebenläufigkeit: Läufe, die veröffentlichen können, teilen eine Gruppe.</li><li>Git Bash ist auf helen schon bewährt (`ci.yml` nutzt `shell: bash` im Windows-Job).</li><li>`.gitattributes` erzwingt LF (`* text=auto eol=lf`), das Skript bricht also nicht an CRLF.</li></ul>**Abzüge:** <ul><li>Kein regulärer Test für `release.sh` (P7v8-N5).</li><li>Noch nie in echter CI gelaufen.</li></ul> |
| Release/Paketierung | 20 % | 8.8 | **Stark:** <ul><li>Ein `package.yml` für beide Kanäle, die Pakete bleiben gleich.</li><li>Die Release-Assets behalten die Namen, die der Updater erwartet (`Tessera-<v>-windows-x64.msi`, `SHA256SUMS.txt`, `crates/config/src/update.rs:46,216`).</li><li>Testbuilds tragen `X.Y.Z.N` im Namen, auch die Prüfsummendatei.</li><li>Die Prüfung der Versionsressourcen vergleicht jetzt mit `X.Y.Z.N`.</li><li>Das annotierte Tag wird auf genau den gebauten Commit gesetzt. Ein schon vorhandenes Tag auf einem anderen Commit bricht ab.</li><li>Die Attestierung bleibt in `release.yml`, `--signer-workflow` stimmt also weiter.</li></ul>**Abzüge:** <ul><li>P7v8-N3: Tag ohne Release nach „Re-run all jobs“.</li><li>P7v8-N4: Kollision im flachen Buildordner.</li><li>Der echte WiX-/MSI-Lauf fehlt weiter.</li></ul> |
| Enterprise-Readiness | 15 % | 8.7 | **Stark:** <ul><li>Die Prüfungen verhindern doppelte und kleinere Versionen sowie Releases von fremden Branches oder Forks.</li><li>Tags müssen auf `main` liegen.</li><li>Ein Fehler der GitHub-API bricht ab, statt still nicht zu veröffentlichen.</li><li>Der Buildordner wird nur auf einem selbst gehosteten Runner beschrieben, auch wenn `CI_RUNNER` inzwischen gelöscht ist.</li></ul>**Abzüge:** <ul><li>Die Einstellungsanwendung bietet „Also release candidates and test builds“ an (P7v8-M1). Das weckt eine Erwartung, die der Ablauf nie erfüllt.</li><li>Fehlerfall nach dem Taggen (P7v8-N3).</li></ul> |
| Migration von komorebi | 5 % | 9.0 | Unberührt. |
| Konsistenz & Feinschliff | 10 % | 8.5 | **Positiv:** <ul><li>Commit-Text genau, keine Modellnamen.</li><li>`cargo fmt --check` sauber; `clippy -p tessera-build --all-targets -D warnings` sauber.</li><li>Die Kommentare in `crates/build` und `Tessera.wxs` sind auf die neue Zählung gebracht.</li><li>Keine Versionsänderung im PR (Vorgabe 5.5).</li></ul>**Abzüge:** <ul><li>Vorgabe 5.3 fehlt.</li><li>Die Versionstabelle ist veraltet. Sie bleibt es auch nach dem Merge mit #17: Beide PRs lassen sich ohne Konflikt zusammenführen, und #17 ergänzt dort eine Zeile mit `(build <run number>)`.</li></ul> |

**Rechnung:** 0.30·8.4 + 0.20·9.0 + 0.20·8.8 + 0.15·8.7 + 0.05·9.0 + 0.10·8.5
= 2.520 + 1.800 + 1.760 + 1.305 + 0.450 + 0.850 = **8.685 ≈ 8.7**

## Abgleich mit der Vorgabe

| Abschnitt | Stand | Beleg |
|---|---|---|
| 2 Buildnummer `rev-list --count`, `HEAD^2` bei Merge-Commit auf `main` | erfüllt | `release.sh:142-147`; Test: Release-Merge zählt wie der Testbuild (5), der Merge-Commit selbst hätte 6 |
| 2 ≤ 65535, `fetch-depth: 0` | erfüllt | `release.sh:112-115,148`; `package.yml:77-80`, `release.yml:49-52`, `ci.yml` `release-check` |
| 2 lokale Builds ohne Nummer, lokale Skripte zählen gleich | erfüllt (keine lokalen Build-Skripte im Repo) | `releasing.md:41-42`, `crates/build` (fehlt → 0) |
| 2 Datei-/MSI-Version `X.Y.Z.N`, Dateinamen | erfüllt | `release.sh:152,159-165`; `package.yml:102-112,166-169` |
| 3 CI-Auslöser | erfüllt | `ci.yml:10-14` |
| 3 Release-Prüfung | erfüllt | `ci.yml:33-51`, `release.sh:169-179,119-129` |
| 3 Testbuild (Artefakt 14 Tage, Buildordner, `::notice::`) | erfüllt | `testbuild.yml`, `package.yml:191-212` |
| 3 Release auf `main` (Tag vorhanden → Hinweis; sonst bauen, taggen, veröffentlichen; Vorabversion) | erfüllt | `release.sh:181-230`, `release.yml:59-140` |
| 3 Dependabot nach `dev` | erfüllt (schon vorher) | `.github/dependabot.yml:9,17` |
| 4 Release-Regel in der Doku | erfüllt | `releasing.md:71-115` |
| 5.2 sichtbare Anzeige | nicht Umfang (PR #17) | Schnittstelle `TESSERA_BUILD_NUMBER` passt |
| 5.3 Updater-Texte zu Testbuilds korrigieren | **nicht erfüllt** | P7v8-M1 |
| 5.4 Doku mit Versionstabelle, `CLAUDE.md`, `CHANGELOG.md` | weitgehend erfüllt | Tabelle veraltet (P7v8-N1) |
| 5.5 keine Versionsänderung | erfüllt | `Cargo.toml` unverändert (0.6.0) |

## Status der früheren Befunde

Phase 7 hatte nach Versuch 5 keine offenen Befunde. Die Versuche 6 und 7 gehören zu PR #17
(Anzeige der Buildnummer) und sind von diesem PR nur über die Umgebungsvariable
`TESSERA_BUILD_NUMBER` berührt. Die liefert er jetzt als Commit-Zahl statt als Laufnummer, im
selben Format. Die Attestierung (P7v4-N2) bleibt richtig: `releasing.md:209-210` nennt für
automatische Releases `--source-ref refs/heads/main`. Zum Gegenstück in `installation.md` siehe
P7v8-N2.

## Gefundene Probleme

### Kritisch
Keine gefunden.

### Hoch
Keine gefunden.

### Mittel

- **P7v8-M1: Vorgabe 5.3 nicht umgesetzt. Updater-Texte versprechen Testbuilds.**
  - **Belege:**
    - `docs/configuration.md:1701` („`prerelease` also release candidates and test builds“);
    - `crates/config/src/update.rs:67` und `:89-90`, daraus das Schema
      `schema/tessera.schema.json:3376,3387`;
    - die Einstellungsanwendung `crates/settings/src/ui/updates.rs:162` („Also release
      candidates and test builds.“).
  - **Widerspruch:** Die neue `docs/releasing.md:48-50` sagt „Test builds themselves are never
    offered by the updater“, und so arbeitet der Ablauf auch: Testbuilds werden nie als
    GitHub-Release veröffentlicht.
  - **Vorgabe:** Abschnitt 5.3 verlangt ausdrücklich, solche Texte zu korrigieren. PR #17 ändert
    sie ebenfalls nicht (dort gleichlautend).
  - **Behebung:** „test builds“ in allen vier Stellen streichen (z. B. „also release candidates
    (versions such as `0.7.0-rc.1`)“) und das Schema mit `TESSERA_BLESS=1 cargo test -p
    tessera-config` neu erzeugen. Das kann auch in #17 geschehen; einer der beiden PRs muss es
    tun.

### Niedrig

- **P7v8-N1: Versionstabelle mit der alten Laufnummer.**
  - `docs/releasing.md:161-164` nennt als MSI- und Dateiversion weiter `0.2.0.<run number>`.
    Das widerspricht dem Abschnitt „Build numbers“ (`:27-43`) und dem CHANGELOG („instead of the
    run number“).
  - Die Vorgabe 5.4 verlangt die Versionstabelle ausdrücklich.
  - Nach dem Merge mit #17 (ohne Konflikt) stünde zusätzlich die Zeile „`0.2.0-rc.1 (build <run
    number>)`“ darin.
  - **Behebung:** `<run number>` durch die Buildnummer N ersetzen. Eine Zeile für die Dateinamen
    der Testbuilds (`Tessera-0.6.0.712-…`) wäre sinnvoll.
- **P7v8-N2: Prüfanleitung für Nutzer passt nicht mehr zu den automatischen Releases.**
  - `docs/installation.md:97-109` lässt mit `--source-ref refs/tags/v0.2.0` prüfen und sagt,
    das belege den Bau „from the commit of that tag“.
  - Releases aus dem Push auf `main` werden aber im Lauf mit `refs/heads/main` attestiert
    (richtig beschrieben in `releasing.md:209-210`). Mit der Nutzer-Anleitung schlägt die
    Prüfung also fehl, sobald das Repository öffentlich ist.
  - Bis dahin ohne Wirkung, deshalb Niedrig.
  - **Behebung:** `installation.md` auf `refs/heads/main` umstellen und den Fall des Tags von
    Hand nennen.
- **P7v8-N3: Tag ohne Release, wenn `publish` nach dem Taggen scheitert und der Lauf ganz neu
  gestartet wird.**
  - `publish` setzt und pusht zuerst das Tag (`release.yml:102-129`) und lädt danach Artefakt
    und Release hoch (`:130-140`).
  - Scheitert ein späterer Schritt und startet man „Re-run all jobs“ (oder kommt ein weiterer
    Push auf `main`), sieht `check-release` das Tag (`release.sh:223-227`). Es endet grün mit
    dem Hinweis „nothing to release“.
  - Das Release fehlt dann dauerhaft. Ein neuer Tag-Lauf geht nicht, weil das Tag schon
    existiert. Nur „Re-run failed jobs“ oder Löschen des Tags helfen, und die Doku sagt das
    nicht.
  - Der Weg über das Tag von Hand prüft dagegen schon, ob das Release existiert
    (`:205-219`).
  - **Behebung:** Auf `main` bei vorhandenem Tag, das auf `HEAD` zeigt, ebenfalls die
    Releases-API fragen und bei 404 veröffentlichen. Alternativ in `releasing.md` die
    Wiederaufnahme beschreiben („Re-run failed jobs“). Die Vorgabe beschreibt den Fall „Tag
    vorhanden“ nur als Hinweis, deshalb Niedrig.
- **P7v8-N4: Testbuilds anderer Branches können Testbuilds von `dev` im Buildordner
  überschreiben.**
  - Ein Testbuild von Hand auf einem Feature-Branch zählt dessen `HEAD`. Bei gleicher
    Commit-Zahl entsteht derselbe Name `Tessera-0.6.0.N-…` wie bei einem `dev`-Testbuild
    (`release.sh:159-161`).
  - `Copy-Item -Force` überschreibt ihn im flachen Buildordner (`package.yml:199-212`).
  - Damit stimmt `releasing.md:57-59` („lie side by side in one flat folder“) nur für `dev`.
  - **Behebung:** Nur Testbuilds von `dev` kopieren, oder bei anderen Branches ein Kennzeichen
    (Branch oder Kurz-SHA) an den Namen hängen. Die Vorgabe schreibt das Namensschema vor,
    deshalb Niedrig.
- **P7v8-N5: Kein regulärer Test für `release.sh`.**
  - SemVer-Vergleich, `HEAD^2`-Regel, Lock-Prüfung und die Entscheidungen von `check-release`
    sind nur in diesem Review getestet. CI führt das Skript nur im echten Pull Request nach
    `main` aus (`ci.yml:33-51`).
  - Ein Fehler zeigt sich so erst beim Release.
  - **Behebung:** `review-tests/phase-7-attempt-8-release.sh` (oder einen Auszug) als Job in
    `ci.yml` übernehmen. Er braucht nur bash, git, sed, awk und python3 und läuft in etwa einer
    Sekunde.

### Hinweise (kein Befund)

- **Nightly testet `main`:** `nightly.yml` startet per `schedule` und prüft damit den
  Standard-Branch `main`, also den letzten Release-Stand, nicht `dev`. Das war schon vorher so.
  Mit dem neuen Ablauf sehen die langen Property-Tests neuen Code aber erst nach dem Release.
  Ein `ref: dev` im Checkout wäre zu erwägen.
- **Nebenläufigkeit:** In einer GitHub-Concurrency-Gruppe gibt es höchstens einen wartenden Lauf.
  Treffen drei Läufe, die veröffentlichen können, zusammen (Push auf `main`, weiterer Push, Tag
  von Hand), wird der mittlere verworfen. `releasing.md:144-145` („published once“) stimmt
  trotzdem; praktisch ohne Bedeutung.
- **„0.6.0 nie als Release“:** `releasing.md:99-101` und `HANDOFF.md` sagen richtig, dass 0.6.0
  schon Testbuilds trug. Die Release-Prüfung kann das nicht erzwingen: 0.6.0 > v0.5.0 würde mit
  einem Abschnitt `## [0.6.0]` durchgehen. Die Regel bleibt eine Pflicht des Release-PRs.
- **Merge-Methode:** Dass der Release-PR als Merge-Commit gemergt wird, prüft keine CI. Die
  `HEAD^2`-Regel fällt bei Squash still auf `HEAD` zurück. Die Repo-Einstellung (nur
  Merge-Commits für `main`) wäre die passende Absicherung.

## Testlauf

- **Arbeitskopie:** Worktree auf `b988127`; Diff gegen `origin/dev`; PR #17 als `pr17` geholt.
  `git merge-tree b988127 pr17`: ohne Konflikt.
- **Statische Prüfungen:**
  - `actionlint` 1.7.7 (per `go install`) mit `-shellcheck` 0.11.0: keine Meldung für alle fünf
    Workflows.
  - `shellcheck -s bash .github/scripts/release.sh`: keine Meldung.
  - `cargo fmt --all -- --check`: sauber.
  - `cargo clippy -p tessera-build --all-targets --locked -- -D warnings` (cargo 1.97.0):
    sauber.
  - `x86_64-pc-windows-gnu` nicht geprüft; der PR ändert keinen Windows-Code, nur Kommentare.
- **Tests:** `cargo test -p tessera-build --locked`: 10 grün.
- **`release.sh info` im echten Repository:** `0.6.0`, Build 696, `Tessera-0.6.0.696-windows-x64`.
  `Cargo.lock` folgt der Version.
- **Eigener Test** `review-tests/phase-7-attempt-8-release.sh` (Wegwerf-Repositorys unter
  `mktemp`, Bare-Origin, lokale HTTP-Attrappe der Releases-API), **49/49 grün**:
  - `info`:
    - Testbuild zählt `HEAD`.
    - Release-Merge auf `main` und Tag auf dem Merge zählen `HEAD^2` = Nummer des Testbuilds.
    - Probelauf auf anderem Ref und `info test` auf `main` zählen `HEAD`.
    - `GITHUB_ENV` bekommt `TESSERA_BUILD_NUMBER`, `GITHUB_OUTPUT` bekommt `msi`.
    - Flache Kopie wird abgelehnt.
    - Gültige Versionen: `0.6.0-rc.1`, `1.2.3-alpha.beta-1`, `255.255.65535`.
    - Abgelehnte Versionen: `256.0.0`, `0.256.0`, `0.0.65536`, `01.2.3`, `1.2`, `1.2.3+meta`,
      `1.2.3-`, `v1.2.3`.
    - Veraltetes `Cargo.lock` wird abgelehnt.
  - `check-pr`:
    - Annahme von `dev`.
    - Abgelehnt: Feature-Branch, `dev` eines Forks, Version gleich oder kleiner als das letzte
      Tag, fehlender Changelog-Abschnitt, Tag `v0.7.0-rc.1` über 0.6.0.
    - 0.6.0 > `v0.6.0-rc.2`; `rc.10` > `rc.2` (numerisch); fremdes Tag `vfoo` wird ignoriert.
  - `check-release`:
    - Probelauf veröffentlicht nicht.
    - Push auf `main` mit neuer Version veröffentlicht; Push auf `dev` wird abgelehnt.
    - Tag vorhanden → Hinweis, keine Veröffentlichung; ebenso ein späterer Commit auf `main`
      ohne Versionssprung.
    - Tag von Hand:
      - auf `main` ohne Release (404) → veröffentlichen;
      - mit Release (200) → nicht;
      - API-Fehler 500 → Abbruch;
      - Tag passt nicht zu `Cargo.toml` → Abbruch;
      - Tag nicht auf `main` → Abbruch.
    - `0.7.0-rc.1` → `prerelease=true`.
  - `.gitattributes` setzt `eol=lf` für das Skript.
- **Nicht ausgeführt:**
  - kein Workflow-Lauf auf GitHub oder helen;
  - kein WiX/MSI;
  - kein Start gebauter Programme.

## Nur mit echtem CI-Lauf prüfbar

1. Erster Testbuild auf `dev` auf helen:
   - Git Bash führt `release.sh` aus.
   - `runner.environment == 'self-hosted'` greift.
   - Kopie nach `F:\Repositories\Builds`, bzw. `::notice::`, wenn der Ordner fehlt.
   - Artefakt mit 14 Tagen.
2. Erster Release-PR `dev` → `main`: `release-check` grün bzw. rot bei fehlerhafter Version.
3. Push auf `main`:
   - Tag mit `GITHUB_TOKEN` setzen und pushen (auch auf `helen-linux`).
   - Release mit `generate_release_notes`.
   - `retention-days: 0` als Repository-Standard.
4. Nach Veröffentlichung des Repositorys: Attestierung mit `--source-ref refs/heads/main`.

## Begründung der Note

- **Stark:**
  - Die Workflows und das Skript setzen die Abschnitte 2 bis 4 der Vorgabe vollständig und
    sorgfältig um: Rechte, Bedingungen, `needs`, Runner, `fetch-depth`, `HEAD^2`, Vorabversion,
    Tag vorhanden oder nicht, Buildordner.
  - Statische Prüfungen sind ohne Meldung, 49 durchgespielte Fälle grün.
  - Die Buildnummer kommt genau so an, wie PR #17 sie liest.
- **Warum nicht höher:**
  - Vorgabe 5.3 fehlt (M1).
  - Zwei Doku-Stellen sind veraltet (N1, N2).
  - Ein Fehlerfall nach dem Taggen bleibt unbehandelt und undokumentiert (N3).
  - Kollision im Buildordner (N4).
  - Kein regulärer Test für das Skript (N5).
  - Nichts davon ist in echter CI gelaufen.
- **Ergebnis:** 8.7 liegt über der Schwelle von 8.5, also **BESTANDEN**.

## Was für 8.5 fehlt

Nichts; die Schwelle ist erreicht. Zu beheben bleiben P7v8-M1 (vor dem nächsten Release, sonst
widerspricht die Oberfläche dem Ablauf) und die niedrigen Befunde P7v8-N1 bis N5.

## Schulnote für den PR-Kommentar

**2 (gut):** Workflows, Buildnummer und Release-Prüfung erfüllen die Vorgabe sauber und sind
durchgetestet. Es fehlen die Korrektur der Updater-Texte (Vorgabe 5.3) und einige
Doku-Nachträge.
