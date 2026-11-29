# Review Phase 7 – Dokumentation, CI, Release und Paketierung (Versuch 9, Nachtrag: WiX-Installation im MSI-Schritt, PR #22)
**Note: 9.0 / 10** — **BESTANDEN** (Schwelle 8.5)

Reviewer: unabhängiger Review-Agent, Reasoning high.

## Gegenstand und geprüfter Stand

Geprüft wurde der Pull Request #22, Branch `claude/project-thread-oweh9q` auf `6e4256c`, gegen
`origin/dev` (`b47d5c9`). Ich habe in einem eigenen Worktree auf `6e4256c` gearbeitet, Diff
`git diff b47d5c9 6e4256c`, ein Commit, eine Datei (`.github/workflows/package.yml`, +5/−2).

**Anlass:** Der erste Testbuild auf `dev` (`testbuild.yml` → `package.yml`) ist auf dem selbst
gehosteten Windows-Runner (helen) im Schritt „MSI installer“ gescheitert:
„No NuGet sources are defined or enabled“, danach `throw "cannot install wix"`.

**Änderung:** Der Schritt installiert WiX 5.0.2 nicht mehr global
(`dotnet tool install --global wix --version 5.0.2`). Stattdessen:

- Installation nach `$env:RUNNER_TEMP\wix-tool` mit `--tool-path`.
- nuget.org wird ausdrücklich als Quelle mitgegeben (`--add-source https://api.nuget.org/v3/index.json`).
- WiX wird über den vollen Pfad aufgerufen (`& (Join-Path $tools 'wix.exe') build …`) statt
  über `wix` aus dem PATH.

Kriterien, Gewichte und Strenge sind die der Phase-7-Berichte (zuletzt Versuch 8). Am
Produktcode habe ich nichts geändert. Ein eigener Test war nicht nötig: Es gibt keinen Rust-Code
und kein Skript, das sich hier ausführen ließe. Die Belege stehen unter „Testlauf“.

### Zusammenfassung

- **Die Änderung behebt die Ursache.**
  - Die Meldung stammt wörtlich aus dem `NuGetPackageDownloader` des .NET SDK.
    `dotnet tool install` nutzt ihn seit SDK 8 für Global- wie für Tool-Path-Installationen.
  - Geprüft im Quelltext von `dotnet/sdk`, Zweige `release/8.0.4xx` und `release/10.0.1xx`:
    `LoadDefaultSources` nimmt zuerst die aktivierten Quellen aus der NuGet-Konfiguration und
    hängt danach die Quellen aus `--add-source` (`AdditionalSourceFeed`) an. Erst dann prüft es,
    ob die Liste leer ist.
  - Mit `--add-source` ist also auch bei leerer oder deaktivierter Konfiguration (helen) genau
    eine Quelle da.
  - Auf `windows-latest`, wo nuget.org schon eingetragen ist, verwirft SDK 10 die doppelte
    Quelle ausdrücklich (Vergleich über `SourceUri`). SDK 8 fragt sie doppelt ab, was nicht
    schadet.
- **Gleiches Verhalten auf helen und GitHub.**
  - Beide Runner führen denselben Schritt ohne Fallunterscheidung aus.
  - `RUNNER_TEMP` leert der Runner zu Beginn und am Ende jedes Jobs. Es gibt also weder einen
    Konflikt „already installed“ noch einen Rest im Benutzerprofil. Auf helen läuft der Runner
    in der Sitzung des Nutzers (`HANDOFF.md:34`), ein globales Tool landete also in dessen
    `~\.dotnet\tools`.
  - Das Paket `wix` 5.0.2 (von nuget.org geladen und geprüft) hat
    `tools/net6.0/any/wix.runtimeconfig.json` mit `"rollForward": "Major"`. Es läuft damit auch
    auf einem Rechner, der nur .NET 8, 9 oder 10 hat.
  - Der Befehlsname ist `wix` (`DotnetToolSettings.xml`). `--tool-path` legt unter Windows den
    Shim `wix.exe` im Zielordner an, der Aufruf `Join-Path $tools 'wix.exe'` stimmt also.
  - WiX 5 braucht keine EULA-Bestätigung (die kam erst mit v6). `Tessera.wxs` nutzt keine
    Erweiterung, `wix extension add` wird also nicht gebraucht.
- **Release-Läufe sind mit abgedeckt.** `release.yml` ruft denselben wiederverwendbaren
  `package.yml` (Kanal `release`) auf. Probelauf und Tag von Hand gehen über denselben Weg.
  Attestierung (`attest`), Veröffentlichung und Asset-Namen sind unberührt.
- **Keine weitere Stelle mit demselben Problem.**
  - Im Repository gibt es keinen Ordner `scripts/`. `.github/scripts/release.sh` ruft weder
    WiX noch dotnet auf.
  - Kein anderer Workflow installiert WiX oder ein .NET-Tool, `setup-dotnet` kommt nicht vor.
  - Nur der Kopfkommentar von `packaging/wix/Tessera.wxs:7-8` zeigt `wix build …` für den Bau
    von Hand. Das ist eine Anleitung für Entwickler, kein CI-Pfad (siehe Hinweise).
  - Kein Test liest Workflow-Inhalte (`git grep` nach `.github/workflows`, `package.yml` und
    `release.yml` in `crates/` und `review-tests/` ohne Treffer).
- **Lücke (Niedrig):** Was der Windows-Runner für den Paketbau braucht (.NET SDK, Zugang zu
  `api.nuget.org`), steht weiter nirgends in der Doku (P7v9-N1).

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Doku: Vollständigkeit & Genauigkeit | 30 % | 8.8 | **Stark:** <ul><li>Der neue Kommentar in `package.yml:164-165` nennt Grund und Absicht genau: keine NuGet-Quelle auf helen, kein globales Tool zwischen Jobs.</li><li>Keine Doku-Stelle beschreibt die alte globale Installation, also ist auch keine veraltet (`docs/releasing.md:116-126` beschreibt den Lauf ohne WiX-Einzelheiten, das stimmt weiter).</li><li>Für einen CI-Fix an einem noch nicht veröffentlichten Ablauf ist kein CHANGELOG-Eintrag nötig.</li></ul>**Abzüge:** <ul><li>P7v9-N1: Voraussetzungen des Windows-Runners nicht dokumentiert. `HANDOFF.md:34-41` nennt für Windows nur die eigenen Rust-Ordner.</li></ul> |
| CI-Qualität | 20 % | 9.2 | **Stark:** <ul><li>`actionlint` 1.7.7 mit `shellcheck` 0.11.0: keine Meldung für alle Workflows.</li><li>Die Ursache ist an der Quelle behoben, nicht umgangen: eine Quelle für genau diesen Aufruf, keine Änderung an der Konfiguration des Runners.</li><li>Kein Zustand zwischen Jobs. Das Muster passt zu `cargo-about` im selben Workflow (`RUNNER_TEMP`, Aufruf über vollen Pfad, `package.yml:133-139`).</li><li>Die Prüfung von `$LASTEXITCODE` nach beiden nativen Aufrufen bleibt.</li><li>Pfade mit Leerzeichen sind durch `Join-Path`/`&` abgedeckt.</li></ul>**Abzüge:** <ul><li>Noch nicht in echter CI gelaufen (der Testbuild auf dem Branch läuft parallel, sein Ergebnis lag nicht vor).</li></ul> |
| Release/Paketierung | 20 % | 9.0 | **Stark:** <ul><li>Der MSI-Schritt ist für beide Kanäle und beide Runner-Arten repariert.</li><li>Die WiX-Version bleibt fest (5.0.2), das MSI also unverändert.</li><li>Die `wix build`-Argumente sind Wort für Wort gleich geblieben.</li></ul>**Abzüge:** <ul><li>Der echte WiX/MSI-Lauf fehlt weiter.</li><li>Unverändert offen: P7v8-N3 und N4.</li></ul> |
| Enterprise-Readiness | 15 % | 9.0 | **Stark:** <ul><li>Kein globales Tool mehr auf dem gemeinsam genutzten Rechner des Nutzers.</li><li>Der Bau hängt nicht von der persönlichen NuGet-Konfiguration auf helen ab.</li><li>Die Quelle ist fest nuget.org über HTTPS, die Version fest gepinnt. nuget.org erlaubt keinen erneuten Upload einer Version.</li></ul>**Abzüge:** <ul><li>WiX ist anders als `cargo-about` (`package.yml:55-56,136`) nicht über SHA-256 gepinnt. Das war schon vorher so, deshalb nur als Hinweis.</li></ul> |
| Migration von komorebi | 5 % | 9.0 | Unberührt. |
| Konsistenz & Feinschliff | 10 % | 9.0 | **Positiv:** <ul><li>Kleiner, gezielter Commit.</li><li>Die Nachricht beschreibt Fehler, Ursache und Änderung genau.</li><li>Ein Modellname steht nur in der vorgeschriebenen `Co-Authored-By`-Zeile (erlaubte Ausnahme nach `CLAUDE.md`).</li><li>`git diff --check` sauber.</li><li>PR zielt auf `dev`.</li></ul>**Abzüge:** <ul><li>„nothing global stays on the machine“ in der Commit-Nachricht stimmt nicht ganz: Der HTTP-Cache von NuGet im Benutzerprofil bleibt (siehe Hinweise).</li></ul> |

**Rechnung:** 0.30·8.8 + 0.20·9.2 + 0.20·9.0 + 0.15·9.0 + 0.05·9.0 + 0.10·9.0
= 2.640 + 1.840 + 1.800 + 1.350 + 0.450 + 0.900 = **8.980 ≈ 9.0**

## Status der früheren Befunde (Versuch 8)

| Befund | Status | Beleg |
|---|---|---|
| P7v8-M1 Updater-Texte versprechen Testbuilds | behoben (in PR #19, vor diesem Commit) | `docs/configuration.md:1716`, `crates/config/src/update.rs:67,91`, `crates/settings/src/ui/updates.rs:162`: „Test builds are never offered“ |
| P7v8-N1 `<run number>` in der Versionstabelle | behoben (in PR #19) | `docs/releasing.md:164`: `0.2.0.<build number>` |
| P7v8-N2 `installation.md` prüft mit `refs/tags/…` | unverändert offen, nicht Gegenstand | `docs/installation.md:104` |
| P7v8-N3 Tag ohne Release nach „Re-run all jobs“ | unverändert offen, nicht Gegenstand | `release.yml`/`release.sh` unberührt |
| P7v8-N4 Kollision im Buildordner | unverändert offen, nicht Gegenstand | `package.yml:202-215` unverändert |
| P7v8-N5 kein regulärer Test für `release.sh` | unverändert offen, nicht Gegenstand | `ci.yml:51` ruft nur `check-pr` auf |

## Gefundene Probleme

### Kritisch
Keine gefunden.

### Hoch
Keine gefunden.

### Mittel
Keine gefunden.

### Niedrig

- **P7v9-N1: Voraussetzungen des Windows-Runners für den Paketbau nicht dokumentiert.**
  - **Was der Schritt jetzt voraussetzt:**
    - ein .NET SDK (für `dotnet tool install`; als Laufzeit für WiX genügt dank `rollForward`
      jede ab .NET 6);
    - ausgehendes HTTPS zu `api.nuget.org`.
  - Dass auf helen keine NuGet-Quelle eingerichtet ist und der Workflow sie deshalb selbst
    mitgibt, steht nur im Kommentar `package.yml:164-165`.
  - `HANDOFF.md:34-41` beschreibt die Runner auf helen genau (Linux-Image mit build-essential,
    curl, tar; Windows mit eigenen Rust-Ordnern). Das .NET SDK nennt es nicht, ebenso wenig den
    Zugang zu nuget.org und github.com (für `cargo-about`).
  - Wer helen neu aufsetzt, merkt das erst am gescheiterten MSI-Schritt, wie bei diesem Anlass.
  - **Behebung:** In `HANDOFF.md` beim Windows-Runner einen Halbsatz ergänzen, etwa: „.NET SDK
    für WiX (der Workflow installiert WiX 5.0.2 je Job aus nuget.org, eine NuGet-Quelle muss
    nicht eingerichtet sein)“. Wahlweise einen Satz in `docs/releasing.md` beim Testbuild bzw.
    Release-Lauf. Die Doku ist intern und der Workflow-Kommentar genau, deshalb Niedrig.

### Hinweise (kein Befund)

- **`--add-source` statt einer festen Quelle:**
  - `--add-source` nimmt die Quellen aus der NuGet-Konfiguration des Runners mit dazu.
  - Richtet jemand auf helen später eine Paketzuordnung (`packageSourceMapping`) ohne Muster
    für `wix` ein, bricht der SDK schon vor den zusätzlichen Quellen ab. Die Meldung wäre dann
    `FailedToFindSourceUnderPackageSourceMapping`.
  - Wer den Schritt ganz unabhängig von der Konfiguration machen will, kann
    `--configfile` mit einer eigenen, kleinen `nuget.config` im Repository nutzen (gibt es auch
    im SDK 8). Im SDK 10 ersetzt auch `--source` alle Quellen.
  - Für den heutigen Stand ist `--add-source` richtig und ausreichend.
- **„Nichts Globales“:**
  - Das Tool selbst bleibt nicht auf dem Rechner.
  - Der HTTP-Cache von NuGet (`%LOCALAPPDATA%\NuGet\v3-cache`) und die First-Run-Marke des SDK
    im Profil des Runner-Benutzers bleiben aber.
  - Das ist harmlos und betrifft nur die Commit-Nachricht, nicht die Doku.
- **Pin über Prüfsumme:** `cargo-about` und `cargo-deny` sind über SHA-256 gepinnt, WiX nur
  über die Version. Wer das angleichen will, lädt `wix.5.0.2.nupkg` direkt, prüft den Hash und
  installiert mit `--add-source <Ordner>`. Das war schon vorher so und ist kein Befund dieses
  Commits.
- **Bau von Hand:** `packaging/wix/Tessera.wxs:7-8` zeigt `wix build …` und setzt `wix` im PATH
  voraus, ohne zu sagen, wie man WiX bekommt. Wer auf helen von Hand
  `dotnet tool install --global wix` aufruft, trifft auf dieselbe fehlende NuGet-Quelle. Für
  die CI hat das keine Bedeutung.

## Testlauf

- **Arbeitskopie:** Worktree auf `6e4256c`, Diff gegen `b47d5c9`, ein Commit, eine Datei.
  `git diff --check`: sauber.
- **Statisch:** `actionlint` 1.7.7 mit `-shellcheck` (0.11.0): keine Meldung für alle
  Workflows. Den PowerShell-Text prüft `actionlint` nicht. Ich habe ihn von Hand gelesen:
  Backtick-Fortsetzungen, Prüfung von `$LASTEXITCODE`, Aufruf über `&`.
- **WiX-Paket:** `wix.5.0.2.nupkg` von `api.nuget.org/v3-flatcontainer` geladen und geprüft:
  - Paket-ID `wix`, Typ `DotnetTool`;
  - Befehl `wix` (`DotnetToolSettings.xml`);
  - `wix.runtimeconfig.json`: `tfm net6.0`, `rollForward: Major`.
- **.NET-SDK-Quelltext** (`dotnet/sdk`, `src/Cli/dotnet/NugetPackageDownloader/NuGetPackageDownloader.cs`):
  - in `release/8.0.4xx` und `release/10.0.1xx`: Die Meldung „No NuGet sources are defined or
    enabled“ kommt erst nach dem Anhängen von `AdditionalSourceFeed`;
  - in `release/10.0.1xx`: doppelte Quellen werden über `SourceUri` verworfen;
  - `ToolInstallGlobalOrToolPathCommand.cs` (10.0.1xx) reicht `--add-source` als
    `additionalFeeds` an genau diesen Pfad weiter.
- **Suche im Repository** nach `wix`, `nuget`, `dotnet` und `setup-dotnet` (ohne
  `docs/reviews/`): Treffer nur im geänderten Schritt, im Kopfkommentar von `Tessera.wxs` und
  in Testdaten (`.wixpdb`-Asset von v0.1.0). Kein Test prüft Workflow-Inhalte.
- **Nicht ausgeführt:**
  - kein Windows-Lauf;
  - keine Reproduktion mit einem echten .NET SDK (der Download-Server des SDK ist aus dieser
    Umgebung gesperrt);
  - das Ergebnis des parallelen Testbuilds auf dem Branch lag nicht vor;
  - `cargo fmt`, `clippy` und `--target x86_64-pc-windows-gnu` sind entfallen, weil der Commit
    keinen Rust-Code ändert.

## Nur mit echtem CI-Lauf prüfbar

1. Testbuild auf helen: `dotnet tool install … --tool-path` lädt WiX trotz leerer
   NuGet-Konfiguration, `wix.exe` baut das MSI, die Kopie in den Buildordner enthält das MSI.
2. Derselbe Lauf auf `windows-latest` (`CI_RUNNER` nicht gesetzt): keine Störung durch die
   doppelte Quelle nuget.org.
3. Erster Release-Lauf auf `main`: MSI mit den Release-Namen, Attestierung unverändert.

## Begründung der Note

- **Stark:**
  - Die Änderung trifft die Ursache genau. Der Quelltext des SDK belegt das für SDK 8 und 10.
  - Sie funktioniert ohne Fallunterscheidung auf helen und auf GitHub.
  - Sie beseitigt nebenbei globalen Zustand auf dem Rechner des Nutzers und deckt Release,
    Probelauf und Tag von Hand mit ab, weil alles über `package.yml` geht.
  - Die statischen Prüfungen sind ohne Meldung.
- **Warum nicht höher:**
  - Die Voraussetzungen des Runners stehen nur im Workflow-Kommentar (N1).
  - Der WiX-Lauf ist noch nie echt gelaufen.
  - Die offenen Niedrig-Befunde aus Versuch 8 bleiben (nicht Gegenstand).
- **Ergebnis:** 9.0 liegt über der Schwelle von 8.5, also **BESTANDEN**.

## Was für 8.5 fehlt

Nichts; die Schwelle ist erreicht. Zu beheben bleibt P7v9-N1 (Niedrig), dazu weiter P7v8-N2 bis
N5 aus Versuch 8.

## Schulnote für den PR-Kommentar

**1 (sehr gut):** Der Fix behebt den Fehler „No NuGet sources“ an der Ursache, wirkt auf helen und
GitHub gleich und lässt kein globales Tool zurück. Offen ist nur ein Doku-Halbsatz zu den
Voraussetzungen des Windows-Runners.
