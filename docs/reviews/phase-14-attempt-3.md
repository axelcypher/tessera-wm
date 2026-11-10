# Review Phase 14 – Automatische Updates (Versuch 3, Nachtrag)
**Note: 8.8 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung
Nachtrag-Prüfung von `c5f464e` (`git diff a3cf911..c5f464e`) gegen die Befunde aus Versuch 2.
Der Review beschränkt sich auf die Änderung.

- **P14v2-M1** ist im Kern behoben: `System::folders` lässt das Betriebssystem die Ordner
  wählen. Ein erhöhtes Tessera schreibt das MSI nach `C:\ProgramData\Tessera\updates` (vom MSI
  mit `O:BA`, Vollzugriff nur für Administratoren/SYSTEM, Lesen für Benutzer, vererbbar), prüft
  vorher, dass `ProgramData\Tessera` ein echter Ordner und kein Link ist, und verweigert sonst
  (kein Rückfall auf den Nutzerordner, getestet). Das Protokoll schreibt der nicht erhöhte
  `msiexec` nach `%TEMP%`; Tessera selbst fasst es nicht an, alte Protokolle werden nur gelöscht,
  wenn sie neben dem Installer liegen. Im Nutzerordner wird nichts mehr geschrieben oder gelöscht.
- **P14v2-N1/N2** sind behoben (Satz zurück am richtigen Punkt; `UpdateStatus::elevated`,
  *Install* in den Einstellungen abgeschaltet mit Hinweis auf das Tray, CLI bricht früh ab).

Rest-Risiko **P14v3-N1 (Niedrig):** Geprüft wird nur `ProgramData\Tessera`, nicht der
Unterordner `updates`. Ein vor der Installation vom Nutzer angelegter Ordner (jeder Benutzer darf
in `C:\ProgramData` Ordner anlegen, heute per `icacls` bestätigt) mit einer Junction `updates`
übersteht das Setzen der Rechte durch das MSI und wird verfolgt (Mechanik per Test bestätigt).
Dazu fehlt `elevated` in der IPC-Doku (P14v3-N2).

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 9.0 | Ordnerwahl sauber über den Trait, Fehler statt Rückfall, Name wird jetzt vor `create_dir_all` geprüft, Protokoll im Temp-Ordner wird von Tessera nicht gelesen oder gelöscht. `msiexec` (Client mit Nutzerrechten, Dienst als SYSTEM) kann das MSI lesen (vererbtes `BU:RX`, Sperre teilt Lesen) und das Protokoll in den eigenen Temp-Ordner schreiben. Alle Tests grün. |
| Erfüllung des Auftrags | 20 % | 8.9 | Alle drei Befunde aus Versuch 2 umgesetzt; P14-M1 (privates Repository) liegt weiter beim Auftraggeber. |
| Testqualität & Abdeckung | 15 % | 8.6 | `the_system_chooses_the_folders` deckt Ordnerwahl, unberührten Nutzerordner und Fehlerfall ab; `junctions_are_not_protected_folders` prüft die Link-Erkennung echt mit `mklink /J`. Ersatz für den Junction-Test aus Versuch 2 ist für den geprüften Ordner angemessen, deckt aber den Unterordner nicht ab (P14v3-N1); der erhöhte Zweig von `WinUpdateSystem::folders` ist ohne Test (ohne Erhöhung kaum testbar, vertretbar). |
| Codequalität / Wartbarkeit | 10 % | 9.0 | Kleine, klar kommentierte Änderung; `write_installer` als freie Funktion mit expliziten Ordnern; Standard-Implementierung im Trait hält andere Plattformen unverändert. Clippy sauber. |
| Sicherheit | 10 % | 8.4 | Der bestätigte Angriff aus Versuch 2 (Junction im Nutzerordner) ist geschlossen; `TESSERA_MACHINE_HOME` wirkt nur in Debug-Builds (`paths.rs:114`). Abzug für P14v3-N1: Vorbereitung vor der Installation nötig, dann aber dasselbe Schreib-/Löschprimitiv. Die vorhandene Prüfung von Besitzer und DACL (`tessera_config::trust::check_acl`) wird nicht genutzt. |
| Konfiguration & Doku | 10 % | 8.7 | `configuration.md` und `installation.md` beschreiben Ordner, Protokoll und den Weg über Tray/erhöhtes Terminal korrekt. Abzug: P14v3-N2. |

Gewichtet: 0.35·9.0 + 0.20·8.9 + 0.15·8.6 + 0.10·9.0 + 0.10·8.4 + 0.10·8.7 = 3.150 + 1.780 + 1.290 + 0.900 + 0.840 + 0.870 = **8.830 ≈ 8.8**

## Status früherer Befunde
| Befund | Status | Nachweis |
|---|---|---|
| P14v2-M1 (Mittel) | behoben (Rest siehe P14v3-N1) | `crates/daemon/src/updater.rs:526-528` (Ordner vom System, Protokolle nur neben dem Installer gelöscht), `:578-596` (`write_installer`); `crates/daemon/src/win/update.rs:50-52` (`protected_folder`), `:149-164` (erhöht: `ProgramData\Tessera\updates` bzw. `%TEMP%`, sonst Fehler); `packaging/wix/Tessera.wxs:117-122` (ACL `O:BAG:BAD:PAI(A;OICI;FA;;;BA)(A;OICI;FA;;;SY)(A;OICI;0x1200a9;;;BU)`). Tests `the_system_chooses_the_folders`, `win::update::tests::junctions_are_not_protected_folders`. |
| P14v2-N1 (Niedrig) | behoben | `docs/configuration.md:347-348`. |
| P14v2-N2 (Niedrig) | behoben | `crates/config/src/update.rs:409-410`, `crates/daemon/src/manager.rs:1789`, `crates/settings/src/ui/updates.rs:134`, `:144-153`, `:171-172`, `crates/cli/src/main.rs:620-626`, `docs/installation.md:285-291`. |
| P14-M1 (Mittel) | unverändert (außerhalb des Codes) | Repository privat; Doku und 404-Meldung wie in Versuch 2. |
| P14-N4 (Niedrig) | teilweise | Wie in Versuch 2: `WinHttp::download`, Balloon-Klick und CLI-Ablauf ohne Test. |

## Neue Befunde

### Niedrig

**P14v3-N1 – Junction im Unterordner `updates` wird verfolgt** —
`crates/daemon/src/win/update.rs:157-163`, `crates/daemon/src/updater.rs:582-592`.
Geprüft wird nur `ProgramData\Tessera`. Benutzer dürfen in `C:\ProgramData` Ordner anlegen
(`BU:(CI)(WD,AD,WEA,WA)`, `ERSTELLER-BESITZER:F`). Legt ein nicht erhöhter Prozess vor der
Installation `ProgramData\Tessera\updates` als Junction an, setzt das MSI zwar Besitzer und DACL
von `Tessera`, lässt aber die vorhandenen Einträge darin stehen (der Nutzer bleibt Besitzer der
Junction). Ein erhöhtes Tessera löscht dann `Tessera-*.msi` im Ziel und schreibt das MSI dorthin –
dasselbe Primitiv wie P14v2-M1, nur mit Vorbereitung vor der Installation und Bestätigung im Tray.
**BESTÄTIGT** (Mechanik): `p14v3_bug_a_junction_below_the_machine_folder_is_followed` – die
Prüfung des Elternordners besteht, `write_installer` schreibt durch die Junction und löscht eine
fremde `Tessera-keep.msi`. Behebung: nach `create_dir_all` auch `updates` mit
`protected_folder` prüfen (besser: Besitzer/DACL von `Tessera` und `updates` mit
`tessera_config::trust::check_acl` prüfen, wie bei den Maschinendateien) und sonst verweigern;
Test übernehmen.

**P14v3-N2 – `elevated` fehlt in der IPC-Doku** — `docs/ipc.md:153-173`. Das neue Feld von
`update-status` steht weder im Text noch im JSON-Beispiel (dort fehlt es neben `installable`).
Einen Satz und das Feld im Beispiel ergänzen.

## Ausgeführte Prüfungen
- **Basis:** Worktree `F:\Repositories\GitHub\tessera-wm-update`, `c5f464e` gegen `a3cf911`;
  dazu gelesen: `packaging/wix/Tessera.wxs` (Ordner und ACL), `tessera_config::paths::machine_dir`
  (`TESSERA_MACHINE_HOME` nur mit `debug_assertions`), `tessera_config::trust`.
- `cargo +1.97.0 fmt --all -- --check` → Exit 0.
- `cargo +1.97.0 clippy --workspace --all-targets -- -D warnings` → Exit 0.
- `cargo +1.97.0 test -p tessera-daemon -p tessera-cli -p tessera-settings -p tessera-config`
  → alle grün (u. a. Daemon-Lib 297 bestanden/2 ignoriert, Config 273, Settings 311), Exit 0.
- `cargo +1.97.0 check --workspace --all-targets --target x86_64-pc-windows-gnu` → Exit 0 (nur
  die bekannten `windres`-Warnungen).
- `icacls C:\ProgramData` und `icacls C:\ProgramData\Tessera` (nur lesend): Benutzer dürfen in
  `ProgramData` Ordner anlegen; `ProgramData\Tessera` trägt die erwartete Admin-ACL.
- **Eigene Tests:** `review-tests/phase-14-attempt-3.rs`, temporär per `include!` am Ende von
  `crates/daemon/src/updater/tests.rs` eingebunden, danach zurückgesetzt. 1 Test
  `p14v3_bug_*`, schlägt erwartungsgemäß fehl (P14v3-N1).
- **Nicht durchgeführt:** echte Installation (auch nicht `msiexec` aus `ProgramData` mit
  Protokoll in `%TEMP%`), erhöhter Lauf von `WinUpdateSystem::folders`, Browser.
- **Aufräumen:** Produktcode unverändert (`git status` zeigt nur die Review-Testdatei und diesen
  Bericht).
