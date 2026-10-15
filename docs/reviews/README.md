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
| 2 – Konfiguration, IPC, Common, CLI | 1 | 6.7 | nicht bestanden | [phase-2-attempt-1.md](phase-2-attempt-1.md) |
| 2 – Konfiguration, IPC, Common, CLI | 2 | 8.0 | nicht bestanden | [phase-2-attempt-2.md](phase-2-attempt-2.md) |
| 2 – Konfiguration, IPC, Common, CLI | 3 | 8.4 | vorläufig angenommen (Entscheidung des Auftraggebers) | [phase-2-attempt-3.md](phase-2-attempt-3.md) |
| 3 – Windows-Daemon | 1 | 7.2 | nicht bestanden | [phase-3-attempt-1.md](phase-3-attempt-1.md) |
| 3 – Windows-Daemon | 2 | 8.4 | nicht bestanden | [phase-3-attempt-2.md](phase-3-attempt-2.md) |
| 4 – Statusleiste tessera-bar | 1 | 7.7 | nicht bestanden | [phase-4-attempt-1.md](phase-4-attempt-1.md) |
| 4 – Statusleiste tessera-bar | 2 | 8.2 | nicht bestanden | [phase-4-attempt-2.md](phase-4-attempt-2.md) |
| 4 – Statusleiste tessera-bar | 3 | 8.7 | **bestanden** | [phase-4-attempt-3.md](phase-4-attempt-3.md) |
| 5 – Animierte Wallpaper und RGB | 1 | 7.1 | nicht bestanden | [phase-5-attempt-1.md](phase-5-attempt-1.md) |
| 5 – Animierte Wallpaper und RGB | 2 | 8.5 | **bestanden** | [phase-5-attempt-2.md](phase-5-attempt-2.md) |
| 6 – Einstellungsanwendung | 1 | 7.4 | nicht bestanden | [phase-6-attempt-1.md](phase-6-attempt-1.md) |
| 6 – Einstellungsanwendung | 2 | 8.2 | nicht bestanden | [phase-6-attempt-2.md](phase-6-attempt-2.md) |

## Offene Punkte (Stand 15.10.2026)

- **Phase 1:** Die Korrekturen für Versuch 5 sind umgesetzt (alle 19 Tests des Reviewers aus
  Versuch 4 sind grün); der Review von Versuch 5 steht aus. Der erweiterte Property-Test des
  Reviewers (`rv4_random_sessions_ext_*`) ist vorerst `#[ignore]`: Er findet bei 50 000+ Fällen
  noch seltene Fälle, z. B. Vollbild → native Maximierung → `toggle-maximize` (ein maximiertes
  Fenster wird in eine Kachel gesetzt).
- **Phase 2:** Mit 8.4 vorläufig angenommen. Offen aus Versuch 3: M1 (Policy-Sperren über
  Workspace-Einstellungen der Benutzerdatei umgehbar), M2 (nicht lesbare Policy wird ignoriert)
  und die niedrigen Befunde N1–N10.
- **Phase 3:** Versuch 2 mit 8.4 knapp nicht bestanden. Die Korrekturen für Versuch 3 sind
  umgesetzt (M1–M4, N1–N7; alle 14 Tests des Reviewers sind als `manager/tests_rv3_2.rs` Teil
  der Crate und grün). Die Simulation bildet jetzt Mover-Fix-ups mit Geometrie-Orakel, den
  asynchronen Style-Worker mit hängenden Fenstern, Titelleisten und `SW_SHOW` ohne Restore ab;
  die dabei gefundenen Fälle sind behoben und in den Regressionstabellen. Der Review von
  Versuch 3 steht aus.
- **Phase 4:** Mit 8.7 bestanden. Offen sind nur niedrige Befunde (V3-N1 bis V3-N6, davon zwei
  zur Migration) sowie die `--stats`-Messung unter Windows.
- **Phase 6:** Korrekturen für Versuch 3 umgesetzt (alle Befunde aus Versuch 2); Review steht aus.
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
