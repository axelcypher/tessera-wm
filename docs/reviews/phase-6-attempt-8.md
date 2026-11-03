# Review Phase 6 – Einstellungsanwendung (Versuch 8, Nachprüfung: Korrekturen P6v7-N1 und Einstellungs-Teil von P7v4-N1)
**Note: 9.2 / 10** — **BESTANDEN** (Schwelle 8.5)

## Gegenstand und geprüfter Stand

Geprüft wurde `dev` auf `9ae6702` (eigener Worktree, per `git reset --hard dev`). Gegenstand ist
der Korrektur-Commit `9ebf1d0`, soweit er die Einstellungsanwendung und den Autostart betrifft,
und seine Wechselwirkungen:

- **P6v7-N1:**
  - Der Setter `set_elevated_task` ist entfernt; die Tests nutzen `set_task_search`
    (`settings/src/autostart.rs`, `ui/startup.rs`).
  - `tesserac autostart status` vergleicht den Eintrag mit `autostart::status` statt ihn nur mit
    `read` zu lesen und weist auf ein anderes `tessera.exe` hin
    (`crates/cli/src/main.rs:987-1028`, Aufruf `:1192`).
  - Die Doku verspricht nicht mehr, dass nicht lesbare Aufgaben sicher genannt werden, und sagt,
    dass `status` die erhöhte Aufgabe nur bei vorhandenem Eintrag nennt.
- **Einstellungs-Teil von P7v4-N1** (der Notausgang selbst wird in
  `phase-7-attempt-5.md` bewertet): `App::new` ist in `App::create` (ohne verstecktes Fenster)
  und `session_end::watch` aufgeteilt. Damit läuft der App-Pfad des Installer-Schließens
  kopflos im Test (`ui/review_p7a4.rs`, `eframe::Frame::_new_kittest`).

Kriterien, Gewichte und Strenge sind die aus Versuch 7. Am Produktcode habe ich nichts geändert.
Meine Tests liegen in `review-tests/phase-7-attempt-5-app.rs` (gemeinsam mit Phase 7, weil sie
denselben App-Pfad prüfen).

### Zusammenfassung

- **P6v7-N1 ist in allen vier Punkten behoben.**
  - Setter weg, kein Aufrufer mehr.
  - `status` erkennt einen veralteten Eintrag (anderes Programm) wie der Schalter. Ein Eintrag
    mit eigenem `--config` wird bewusst nicht beanstandet, weil `autostart enable --config` ihn
    absichtlich schreibt.
  - Die Doku zu nicht lesbaren Aufgaben ist jetzt vorsichtig formuliert, an allen drei Stellen
    (`installation.md:227-233`, `settings.md:568-571`, `daemon.md:53-55`) und im CHANGELOG.
- **Die Aufteilung `App::create`/`App::new` ist sauber.** `watch` wird nur in `App::new`
  aufgerufen, der Produktpfad ist unverändert. Die neuen App-Tests prüfen genau die Lücke aus
  Phase 7, Versuch 4.
- **Keine neuen Befunde**, nur Hinweise (siehe unten).

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit (Datenintegrität) | 35 % | 9.3 | <ul><li>`cmd_autostart_status` nutzt dieselbe Vergleichslogik wie der Schalter (`autostart::status`, `Entry::mismatches`, `same_path`). Ein Fehler beim Lesen führt wie vorher zu einer Fehlermeldung, nicht zu einer falschen Aussage.</li><li>Der Hinweis nennt nur `Mismatch::Program`. Ein anderer Konfigurationspfad gilt als Absicht, begründet im Doc-Kommentar (`main.rs:1006-1008`).</li><li>Der vorgeschlagene Befehl erhält den `--config` des Eintrags, gequotet nach den Windows-Regeln (Test mit Leerzeichen im Pfad).</li><li>Die Aufteilung von `App::new` ändert den Produktpfad nicht: Die Reihenfolge Worker → `SessionEnd` → `watch` bleibt, `watch` läuft nach dem Erzeugen der App.</li></ul>**Abzüge:** <ul><li>Wie beim Schalter: `same_path` vergleicht Text, ein 8.3-Kurzname oder ein Pfad über eine Verknüpfung (Junction) gälte als anderes Programm. Dann gäbe es einen falschen Hinweis, aber keine falsche Änderung. Theoretisch, kein Befund.</li></ul> |
| Feature-Vollständigkeit | 20 % | 9.3 | <ul><li>Der in den Versuchen 5 bis 7 offene Punkt „`status` liest nur“ ist erledigt; CLI und Schalter sagen jetzt dasselbe.</li><li>`daemon.md:46-47` beschreibt den neuen Hinweis.</li></ul>**Offen (unverändert, dokumentiert):** <ul><li>Gesucht wird nur im Stammordner der Aufgabenplanung.</li><li>Ob Windows nicht lesbare Aufgaben überhaupt aufzählt, ist weiter unbelegt; die Doku sagt das jetzt.</li></ul> |
| Testqualität & Abdeckung | 15 % | 9.1 | <ul><li>Neu: `an_entry_of_another_installation_is_pointed_out` (CLI, drei Fälle), `ui/review_p7a4.rs` mit vier App-Tests über echte Frames (Schließen, späte Ablehnung mit `CancelClose` und Hinweis, frühe Ablehnung, normales Schließen mit Dialog).</li><li>Meine vier zusätzlichen App-Tests (Ablehnung → sauber → erneuter Versuch schließt; erneuter Versuch mit offenen Änderungen; Abmelden unberührt; Schließen durch den Benutzer nach der Ablehnung) sind grün.</li></ul>**Abzüge:** <ul><li>`eframe::Frame::_new_kittest` ist `#[doc(hidden)]` (`eframe-0.33.3/src/epi.rs:694-696`), also keine stabile Schnittstelle. Ein eframe-Update kann die Tests brechen, aber nicht das Programm. Der Lockfile pinnt die Version.</li><li>Der Test `real_task_search_answers` (übernommen) prüft nur, dass die Suche antwortet, nicht den Zweig „nicht lesbar“; ohne angelegte Aufgabe geht das nicht.</li></ul> |
| Performance / geringe Last | 10 % | 9.1 | Unverändert. `status` liest einen Registry-Wert und sucht wie vorher einmal in der Aufgabenplanung (etwa 20 ms). |
| Codequalität | 10 % | 9.2 | <ul><li>`other_program_note` ist eine reine, getestete Funktion; `cmd_autostart_status` ist klein.</li><li>`App::create` nimmt `Autostart` als Parameter. Die Tests bekommen so einen `MemoryRunKey` und berühren den Run-Schlüssel nicht.</li><li>Clippy 1.97.0 mit `-D warnings` und Formatierung sind sauber.</li></ul> |
| Dokumentation | 10 % | 9.2 | <ul><li>`daemon.md:46-55`, `installation.md:203`, `:227-233`, `settings.md:568-571` und CHANGELOG sind genau: „while the entry exists“, „as far as the Task Scheduler lists them“, „has not been verified“.</li><li>Die Abzüge aus Versuch 7 (`daemon.md:52`, unbelegtes Versprechen) sind beide erledigt.</li></ul> |

**Rechnung:** 0.35·9.3 + 0.20·9.3 + 0.15·9.1 + 0.10·9.1 + 0.10·9.2 + 0.10·9.2
= 3.255 + 1.860 + 1.365 + 0.910 + 0.920 + 0.920 = **9.230 ≈ 9.2**

## Status der Befunde aus Versuch 7

| Befund | Status | Beleg |
|---|---|---|
| P6v7-N1 Alter Setter `set_elevated_task` | **behoben** | Entfernt aus `settings/src/autostart.rs`. Die Tests in `autostart.rs` und `ui/startup.rs:169-170`, `:190-191` nutzen `set_task_search`. Im Code kommt `set_elevated_task` nicht mehr vor, nur noch im Doc-Kommentar von `settings/tests/review_p6a7.rs:10-11`. |
| P6v7-N1 Unbelegte Grundlage (nicht lesbare Aufgaben) | **behoben (Doku)** | `installation.md:227-233` und `settings.md:568-571` sagen „Should the Task Scheduler list … Whether Windows lists such tasks … has not been verified“; `daemon.md:55` und CHANGELOG sagen „as far as the Task Scheduler lists them“. Der Nachweis auf einem Testkonto steht weiter aus (siehe unten). |
| P6v7-N1 `autostart status` liest mit `read` | **behoben** | `crates/cli/src/main.rs:987-1006` (`autostart::status`, Hinweis bei `Mismatch::Program`, `note_elevated_task` bei `Enabled` und `Different`), Test `an_entry_of_another_installation_is_pointed_out`. |
| P6v7-N1 `daemon.md:52` „`enable` and `status` say so“ | **behoben** | `daemon.md:53-55`: „`enable` says so on stderr, and so does `status` while the entry exists“. |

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

- **Test-Schnittstelle von eframe:** `eframe::Frame::_new_kittest` (`crates/settings/src/ui/review_p7a4.rs:62`)
  ist `#[doc(hidden)]`. Bei einem eframe-Update zuerst prüfen, ob es sie noch gibt; sonst die
  App-Tests auf `egui_kittest` umstellen.
- **Pfadvergleich:** `same_path` (`crates/common/src/autostart.rs:625-639`) vergleicht Text. Für
  `tesserac` aus einem Kurznamen-Pfad oder über eine Junction meldete `status` ein anderes
  Programm. Gleiches Verhalten wie der Schalter, nur ein Hinweis.

## Testlauf

- **Arbeitskopie:** `git reset --hard dev` → `9ae6702`; eigenes `target`, am Ende per
  `cargo clean` gelöscht.
- **Statische Prüfungen:**
  - `cargo +1.97.0 fmt --all -- --check`: sauber.
  - `cargo +1.97.0 clippy -p tessera-settings -p tessera-common -p tessera-cli -p tessera-ipc -p tessera-bar -p tessera-config --all-targets --locked -- -D warnings`:
    sauber.
- **Tests:** `cargo +1.97.0 test -p tessera-settings -p tessera-common -p tessera-cli -p tessera-ipc -p tessera-bar -p tessera-config --locked`
  (mit meinen vorübergehend eingehängten Tests): 940 Tests der Projekt-Suites grün, 0 rot, 10 ignoriert; dazu meine vorübergehend eingehängten
  Tests: 9 grün, 1 rot (P2v6-N1, siehe Phase 2, Versuch 6).
  Darunter `ui::review_p7a4` (4), `review_p6a7` (3, mit der echten, nur lesenden Suche in der
  Aufgabenplanung), `autostart::tests`, `ui::startup::tests` und der CLI-Test
  `an_entry_of_another_installation_is_pointed_out`.
- **Eigene Tests** (`review-tests/phase-7-attempt-5-app.rs`, vorübergehend als
  `crates/settings/src/ui/review_p7a5.rs` mit einer `mod`-Zeile in `ui/mod.rs`, danach
  entfernt): 4 grün.
- **Nicht ausgeführt** (Vorgaben): kein `tesserac`-Aufruf (auch nicht `autostart status`), kein
  Schreiben in den Run-Schlüssel, keine Aufgabe angelegt, keine Tessera-Programme gestartet.

## Was offen bleibt

- **Nicht lesbare Aufgabe** (aus Versuch 7): Auf einem Testkonto eine Aufgabe im Stammordner
  anlegen, die der Benutzer nicht lesen darf, und prüfen, ob `tesserac autostart status` sie
  nennt. Die Doku ist bis dahin richtig vorsichtig.
- **`autostart status` mit veraltetem Eintrag** auf echtem Windows, nach dem Verschieben einer
  Installation (hier nur mit `MemoryRunKey` geprüft, weil der Run-Schlüssel nicht beschrieben
  werden darf).

## Begründung der Note

- **Warum höher als Versuch 7 (9.1):**
  - Der Sammelbefund ist vollständig abgearbeitet.
  - Der seit Versuch 5 offene Punkt (`status` liest nur) ist erledigt.
  - Die Doku verspricht nichts Unbelegtes mehr.
  - Der App-Pfad des Installer-Schließens ist jetzt über echte Frames getestet.
- **Warum nicht höher:**
  - Der Zweig „nicht lesbare Aufgabe“ bleibt gegen Windows unbelegt.
  - Die App-Tests hängen an einer versteckten eframe-Schnittstelle.
- **Ergebnis:** Keine Befunde. 9.2 liegt über der Schwelle von 8.5, also **BESTANDEN**.
