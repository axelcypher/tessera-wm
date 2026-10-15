# Review-Protokoll

Jede Projektphase wird von einem unabhängigen Review-Agenten auf einer Skala von 1–10 bewertet.
Bestanden ist eine Phase ab **8.5**. Liegt die Note darunter, werden die gefundenen Probleme behoben
und die Phase erneut geprüft (bis zu vier weitere Versuche). Jeder Bericht wird hier unverändert
abgelegt und begründet die vergebene Note.

| Phase | Versuch | Note | Ergebnis | Bericht |
|-------|---------|------|----------|---------|
| 1 – tessera-core | 1 | 7.4 | nicht bestanden | [phase-1-attempt-1.md](phase-1-attempt-1.md) |
| 1 – tessera-core | 2 | 7.6 | nicht bestanden | [phase-1-attempt-2.md](phase-1-attempt-2.md) |
| 1 – tessera-core | 3 | 8.2 | nicht bestanden | [phase-1-attempt-3.md](phase-1-attempt-3.md) |
| 1 – tessera-core | 4 | 8.0 | nicht bestanden | [phase-1-attempt-4.md](phase-1-attempt-4.md) |
| 1 – tessera-core | 5 | 8.5 | **bestanden** | [phase-1-attempt-5.md](phase-1-attempt-5.md) |
| 2 – Konfiguration, IPC, Common, CLI | 1 | 6.7 | nicht bestanden | [phase-2-attempt-1.md](phase-2-attempt-1.md) |
| 2 – Konfiguration, IPC, Common, CLI | 2 | 8.0 | nicht bestanden | [phase-2-attempt-2.md](phase-2-attempt-2.md) |
| 2 – Konfiguration, IPC, Common, CLI | 3 | 8.4 | vorläufig angenommen (Entscheidung des Auftraggebers) | [phase-2-attempt-3.md](phase-2-attempt-3.md) |
| 2 – Konfiguration, IPC, Common, CLI | 4 | 8.7 | **bestanden** | [phase-2-attempt-4.md](phase-2-attempt-4.md) |
| 3 – Windows-Daemon | 1 | 7.2 | nicht bestanden | [phase-3-attempt-1.md](phase-3-attempt-1.md) |
| 3 – Windows-Daemon | 2 | 8.4 | nicht bestanden | [phase-3-attempt-2.md](phase-3-attempt-2.md) |
| 3 – Windows-Daemon | 3 | 8.6 | **bestanden** | [phase-3-attempt-3.md](phase-3-attempt-3.md) |
| 4 – Statusleiste tessera-bar | 1 | 7.7 | nicht bestanden | [phase-4-attempt-1.md](phase-4-attempt-1.md) |
| 4 – Statusleiste tessera-bar | 2 | 8.2 | nicht bestanden | [phase-4-attempt-2.md](phase-4-attempt-2.md) |
| 4 – Statusleiste tessera-bar | 3 | 8.7 | **bestanden** | [phase-4-attempt-3.md](phase-4-attempt-3.md) |
| 5 – Animierte Wallpaper und RGB | 1 | 7.1 | nicht bestanden | [phase-5-attempt-1.md](phase-5-attempt-1.md) |
| 5 – Animierte Wallpaper und RGB | 2 | 8.5 | **bestanden** | [phase-5-attempt-2.md](phase-5-attempt-2.md) |
| 5 – Animierte Wallpaper und RGB (Nachtrag: QMK, Roccat, Corsair, HID, Szenen) | 3 | 8.2 | nicht bestanden | [phase-5-attempt-3.md](phase-5-attempt-3.md) |
| 6 – Einstellungsanwendung | 1 | 7.4 | nicht bestanden | [phase-6-attempt-1.md](phase-6-attempt-1.md) |
| 6 – Einstellungsanwendung | 2 | 8.2 | nicht bestanden | [phase-6-attempt-2.md](phase-6-attempt-2.md) |
| 6 – Einstellungsanwendung | 3 | 8.6 | **bestanden** | [phase-6-attempt-3.md](phase-6-attempt-3.md) |
| 6 – Einstellungsanwendung (Nachtrag: Szenen-Editor, Suche, Seitenumbau) | 4 | 8.6 | **bestanden** | [phase-6-attempt-4.md](phase-6-attempt-4.md) |
| 7 – Doku, CI, Release und Paketierung | 1 | 7.8 | nicht bestanden | [phase-7-attempt-1.md](phase-7-attempt-1.md) |

## Offene Punkte (Stand 15.10.2026)

- **Phase 1:** Mit 8.5 bestanden. Offen sind nur niedrige Befunde: RV5-1 (nach Neustart oder
  Reload kann ein nativ maximiertes, verstecktes Fenster in Kachelgröße maximiert bleiben),
  RV5-2 (Parken + App-Hide im Minimize-Modus), RV5-3 (geparkte Fenster verlieren ihren Platz
  über Neustart bzw. Monitor-Trennung), D-3 (Doku-Reste) und T-3 (Testlücken; die erweiterten
  Property-Tests sind `#[ignore]`, das Orakel „maximiert füllt den Monitor“ scheitert bei
  300 000+ Fällen gelegentlich).
- **Phase 2:** Versuch 4 mit 8.7 bestanden. Offen sind nur niedrige Befunde: V4-N1
  (`append = ["monitors"]` schaltet die Workspace-Sperre aus), V4-N2 (Maschinenordner, dessen
  Rechte Benutzer nicht lesen dürfen, macht die Policy unwirksam; dokumentiert, README zu weit),
  V4-N3 (Owner-Fallback der IPC-Serverprüfung ohne Integritätsprüfung, vermutet), V4-N4 (Bar lädt
  beim Hot-Reload strikt) sowie Windows-Integrationstests für Rechteprüfung, Shell-Token und
  Pipe-Fallback.
- **Phase 3:** Versuch 3 mit 8.6 bestanden (M1–M4 und N1–N7 aus Versuch 2 behoben). Offen
  sind zwei mittlere Befunde:
  - R3-1: Beim Wiederherstellen schiebt der Executor auch nicht verwaltete Fenster auf ihre
    alte Kachel, z. B. nach `unmanage` und Verschieben.
  - R3-2: Der Property-Test ist im Hide-Modus bei 10 000 Fällen nicht grün. Ein Fall zeigt ein
    von der Anwendung verstecktes Fenster an; im anderen bleibt ein gecloaktes Fenster nach
    einem Stopp versteckt und fehlt in der Recovery-Liste. Die minimalen Sitzungen stehen in
    `review-tests/phase-3-attempt-3.rs`.

  Dazu kommen niedrige Befunde:
  - R3-3: zwei akzeptierte Wettläufe sind unterscheidbar;
  - R3-4: Wettlauf zwischen Mover-Thread und neuer Position;
  - R3-5: Pass-through am Ende eines Oneshot-Modus;
  - R3-6: Doku-Reste;
  - R3-7: kein Integrationstest des echten Executors auf Windows.
- **Phase 4:** Mit 8.7 bestanden. Offen sind nur niedrige Befunde (V3-N1 bis V3-N6, davon zwei
  zur Migration) sowie die `--stats`-Messung unter Windows.
- **Phase 6:** Mit 8.6 bestanden. Offen: P6-N20 (automatisches Neuladen und das nächste Undo
  fassen zwei Änderungen zusammen), P6-N21 (Dialogtext) und die Vorschläge zur
  Übersichtlichkeit (Icon-Gruppen pro Zeile, Gruppierung der allgemeinen Seite, Suche über alle
  Einstellungen, einzeilige Eingabe neuer Tastenbelegungen).
- **Phase 5 (Windows):** Zwei Nanoleaf-Reconnect-Tests laufen unter Windows nicht, weil ihr
  Auslöser (Senden schlägt nach ICMP „port unreachable“ fehl) Linux-Verhalten ist. Zu prüfen:
  Ob der Reconnect unter Windows auch ohne Sendefehler ausgelöst wird (z. B. über die HTTP-API).
- **RGB-Prioritäten des Auftraggebers (14.10.2026):** benötigt werden Gigabyte-Mainboard
  (RGB Fusion 2), die AIO-Wasserkühlung, eine Roccat/Turtle-Beach-Maus, QMK-Tastaturen, WLED und
  die Kopplung an das Wallpaper. Nanoleaf, Govee und Razer sind irrelevant (Befunde dazu
  nachrangig). Die AIO ist eine Corsair H110i; die Tastatur ist eine eigene QMK-Tastatur mit
  selbst geflashter Firmware (Vorschlag: nativer QMK-Treiber über Raw HID mit dem
  OpenRGB-QMK-Protokoll, das in die Firmware eingebaut wird). Offen: genaues Mainboard und
  Mausmodell, H110i-Variante (H110i, H110i GT oder Platinum) und ob OpenRGB als Zwischenschicht
  akzeptabel ist oder native Treiber gewünscht sind.
- **Taskleiste wie TranslucentTB (Wunsch des Auftraggebers, 15.10.2026):** Tessera soll die
  Windows-Taskleiste transparent bzw. mit Blur/Acrylic darstellen (TranslucentTB ist beim
  Auftraggeber fehlerhaft). Zielsystem: Windows 11 25H2 (Build 26200), also die XAML-Taskleiste;
  das geht nur mit Code im Explorer-Prozess (XAML-Diagnoseschnittstelle
  `InitializeXamlDiagnosticsEx`, wie TranslucentTB). Geplant: eine kleine, strikt abgesicherte
  Hilfs-DLL (bei jedem Fehler bleibt die Taskleiste unverändert), Zustände wie TranslucentTB
  (Desktop frei, Fenster maximiert, Startmenü, Suche), Einstellungen in einem Abschnitt
  `[taskbar]`. Benötigte Effekte: Acrylic, klar (transparent) und verwischt (Blur), je Zustand
  wählbar wie in TranslucentTB.
