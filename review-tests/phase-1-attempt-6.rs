// Review Phase 1 – tessera-core, Versuch 6 (Nachtrag zu 4bcea24): Tests des Review-Agenten.
//
// Zum Ausführen:
// 1. Diese Datei nach `crates/core/src/wm/tests_rv6.rs` kopieren und am Ende von
//    `crates/core/src/wm/tests.rs` einbinden: `include!("tests_rv6.rs");`
// 2. In `Harness::apply` (crates/core/src/wm/tests.rs) als erste Zeile einfügen:
//        if rv6_hook(self, e) { return; }
//    (Ohne `RV6_DEFER` ändert der Haken nichts: alle bestehenden Tests verhalten sich gleich.)
// 3. `PROPTEST_CASES=… cargo test --release -p tessera-core rv6_`
//
// Was die Tests prüfen:
// * `run_ops6` ist `run_ops4` (alle Orakel, auch „ein maximiertes Fenster füllt seinen Monitor“)
//   mit zwei Änderungen am simulierten Betriebssystem, die der Daemon so hat bzw. die Windows so
//   macht:
//   - `Effect::Unmaximize` eines versteckten Fensters wird wie im Daemon zurückgestellt
//     (`win/platform.rs`, `deferred_unmaximize`) und erst beim nächsten `Effect::Show` ausgeführt.
//     Bis dahin meldet das Fenster weiter „maximiert“. Der Harness des Projekts wendet es sofort
//     an und prüft damit den neuen Wächter in `expire_pending` nicht (T-3, dritter Punkt).
//     Ein Neustart verwirft die zurückgestellten Aufträge (neuer Daemon-Prozess).
//   - Verlässt ein Fenster das Vollbild, das vorher maximiert war, kehrt es (wie z. B. Browser mit
//     F11) in einem Schritt in die Maximierung zurück. Seit T-3 hebt der Harness „maximiert“ beim
//     Eintritt ins Vollbild auf und stellt es beim Austritt nicht wieder her.
// * `rv6_verify_*`: Einzelfälle zu den neuen Code-Pfaden.

thread_local! {
    /// Defer `Effect::Unmaximize` of hidden windows until Tessera shows them (like the daemon).
    static RV6_DEFER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The deferred requests.
    static RV6_DEFERRED: std::cell::RefCell<BTreeSet<WindowId>> = const { std::cell::RefCell::new(BTreeSet::new()) };
}

/// Hook at the start of `Harness::apply`: `true` when the effect was handled here.
fn rv6_hook(h: &mut Harness, e: &Effect) -> bool {
    if !RV6_DEFER.with(std::cell::Cell::get) {
        return false;
    }
    match e {
        Effect::Unmaximize(id) => {
            let Some(o) = h.os.get(id) else { return false };
            // The daemon defers when it hid the window itself or the window is invisible.
            let hidden_by_tessera = match h.hiding {
                HidingBehaviour::Hide => !o.visible,
                HidingBehaviour::Minimize => o.minimized && !h.user_minimized.contains(id),
            };
            if hidden_by_tessera || !o.visible {
                RV6_DEFERRED.with(|d| d.borrow_mut().insert(*id));
                return true;
            }
            false
        }
        Effect::Show(id) => {
            let deferred = RV6_DEFERRED.with(|d| d.borrow_mut().remove(id));
            if !deferred {
                return false;
            }
            h.apply(e);
            if let Some(o) = h.os.get_mut(id) {
                o.info.flags.maximized = false;
            }
            true
        }
        _ => false,
    }
}

struct Rv6Defer;

impl Rv6Defer {
    fn on() -> Self {
        RV6_DEFER.with(|d| d.set(true));
        RV6_DEFERRED.with(|d| d.borrow_mut().clear());
        Self
    }
}

impl Drop for Rv6Defer {
    fn drop(&mut self) {
        RV6_DEFER.with(|d| d.set(false));
        RV6_DEFERRED.with(|d| d.borrow_mut().clear());
    }
}

/// The application leaves fullscreen; a window that was maximized before returns to it in one
/// step (`was_maximized`: windows that entered fullscreen while maximized).
fn rv6_fullscreen(h: &mut Harness, id: WindowId, was_maximized: &mut BTreeSet<WindowId>) {
    if !h.os_visible(id) {
        return;
    }
    let o = &h.os[&id];
    if !o.info.flags.fullscreen {
        if o.info.flags.maximized {
            was_maximized.insert(id);
        } else {
            was_maximized.remove(&id);
        }
        run_one(h, &Op::Fullscreen((id.0 - 1) as u8));
        return;
    }
    if !was_maximized.remove(&id) {
        run_one(h, &Op::Fullscreen((id.0 - 1) as u8));
        return;
    }
    // A fullscreen session lasts longer than Tessera's 400 ms unmaximize guard (with
    // RV6_FULLSCREEN_FAST the exit follows at once, as in the first runs of this review).
    if std::env::var_os("RV6_FULLSCREEN_FAST").is_none() {
        h.now += 1_000;
    }
    let r = h.rect(id);
    let m = rv3_monitor_rect_of(h, &r)
        .or_else(|| h.wm.monitors().iter().find(|m| m.info.primary).map(|m| m.info.rect))
        .unwrap_or(r);
    let o = h.os.get_mut(&id).unwrap();
    o.info.flags.fullscreen = false;
    o.info.flags.maximized = true;
    o.info.rect = m;
    let info = h.info(id);
    h.event(Event::WindowStateChanged(info));
}

/// `run_ops4` with the daemon's deferred unmaximize and fullscreen → maximized transitions.
fn run_ops6(hiding: HidingBehaviour, ops: &[Op4], defer: bool, fullscreen_back: bool) {
    let _defer = defer.then(Rv6Defer::on);
    let s = property_settings(hiding);
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800), monitor("B", 1000, 1000, 800)]);
    let mut tessera_hidden: BTreeSet<WindowId> = BTreeSet::new();
    let mut was_maximized: BTreeSet<WindowId> = BTreeSet::new();
    for op in ops {
        match op {
            Op4::Ext(ext) => {
                if let Some(n) = rv4_user_op_target(ext)
                    && h.os.get(&w(u64::from(n) + 1)).is_some_and(|o| o.info.flags.cloaked || !o.visible)
                {
                    continue;
                }
                // RV6_NO_SHOW_BYPASS: the user and the application do not bring back a window
                // whose unmaximize is deferred (RV6-1), to look for further failure classes.
                if let Op3::Base(Op::Restore(n) | Op::AppShow(n)) = ext
                    && std::env::var_os("RV6_NO_SHOW_BYPASS").is_some()
                    && RV6_DEFERRED.with(|d| d.borrow().contains(&w(u64::from(*n) + 1)))
                {
                    continue;
                }
                match ext {
                    Op3::Base(Op::Delay(_) | Op::TimeJump | Op::SpawnBatched(_)) => {}
                    Op3::Base(Op::Fullscreen(n)) if fullscreen_back => {
                        rv6_fullscreen(&mut h, w(u64::from(*n) + 1), &mut was_maximized);
                    }
                    Op3::Base(base) => run_one(&mut h, base),
                    Op3::NativeMaximize(n) => {
                        let id = w(u64::from(*n) + 1);
                        if h.os_visible(id) && !h.os[&id].info.flags.maximized && !h.os[&id].info.flags.fullscreen {
                            let r = h.rect(id);
                            let m = rv3_monitor_rect_of(&h, &r)
                                .or_else(|| h.wm.monitors().iter().find(|m| m.info.primary).map(|m| m.info.rect))
                                .or_else(|| h.wm.monitors().first().map(|m| m.info.rect))
                                .unwrap_or(r);
                            let o = h.os.get_mut(&id).unwrap();
                            o.info.flags.maximized = true;
                            o.info.rect = m;
                            let info = h.info(id);
                            h.event(Event::WindowStateChanged(info));
                        }
                    }
                    Op3::NativeRestore(n) => {
                        let id = w(u64::from(*n) + 1);
                        if h.os_visible(id) && h.os[&id].info.flags.maximized {
                            h.os.get_mut(&id).unwrap().info.flags.maximized = false;
                            let info = h.info(id);
                            h.event(Event::WindowStateChanged(info));
                        }
                    }
                    Op3::Reload => {
                        h.tick();
                        h.wm.update_settings(property_settings(hiding)).unwrap();
                        h.settle();
                    }
                    Op3::Restart => {
                        // A new daemon process: it knows nothing of the old one's deferred requests.
                        RV6_DEFERRED.with(|d| d.borrow_mut().clear());
                        rv3_restart(&mut h, hiding, &tessera_hidden);
                    }
                    Op3::DesktopRoundTrip => rv3_virtual_desktop_round_trip(&mut h),
                }
            }
            Op4::Cloak(n) => {
                let id = w(u64::from(*n) + 1);
                if h.os.get(&id).is_some_and(|o| !o.info.flags.cloaked) {
                    rv4_cloak(&mut h, id);
                }
            }
            Op4::Uncloak(n) => {
                let id = w(u64::from(*n) + 1);
                if h.os.get(&id).is_some_and(|o| o.info.flags.cloaked) {
                    rv4_uncloak(&mut h, id);
                }
            }
            Op4::IconicReport(n) => {
                let id = w(u64::from(*n) + 1);
                if h.wm.is_managed(id) && h.os.get(&id).is_some_and(|o| o.minimized) {
                    let mut info = rv4_iconic_info(&h, id);
                    info.title = format!("{} *", info.title);
                    h.os.get_mut(&id).unwrap().info.title.clone_from(&info.title);
                    h.event(Event::WindowTitleChanged(info));
                }
            }
        }
        rv4_report_state_changes(&mut h);
        for (id, v) in &h.wm.known_visible {
            if !*v && h.wm.windows.get(id).is_some_and(|m| m.minimized.is_none()) {
                tessera_hidden.insert(*id);
            }
        }
        tessera_hidden.retain(|id| h.os.get(id).is_some_and(|o| !o.visible || o.minimized));
        h.wm.check_invariants().unwrap_or_else(|e| panic!("invariant violated after {op:?}: {e}"));
        h.assert_no_lost_windows();
        h.assert_user_intent();
        rv3_assert_tessera_minimized_are_managed(&h, hiding);
        rv4_assert_app_hidden_stay_hidden(&h);
        if !h.wm.is_paused() {
            h.assert_consistent();
            rv3_assert_maximized_on_own_monitor(&h);
            rv4_assert_floating_sizes(&h);
            rv4_assert_maximized_fill_monitor(&h);
        }
    }
    h.flush();
    if h.wm.is_paused() {
        let _ = h.cmd("toggle-pause");
    }
    h.flush();
    h.wm.check_invariants().unwrap_or_else(|e| panic!("invariant violated at the end: {e}"));
    h.assert_consistent();
    h.assert_no_lost_windows();
    h.assert_user_intent();
    rv4_assert_app_hidden_stay_hidden(&h);
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: std::env::var("PROPTEST_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(300),
        failure_persistence: None,
        .. ProptestConfig::default()
    })]

    /// Deferred unmaximize of hidden windows (daemon behaviour).
    #[test]
    fn rv6_random_sessions_deferred_unmaximize_hide(ops in proptest::collection::vec(op4(), 1..60)) {
        run_ops6(HidingBehaviour::Hide, &ops, true, false);
    }

    #[test]
    fn rv6_random_sessions_deferred_unmaximize_minimize(ops in proptest::collection::vec(op4(), 1..60)) {
        run_ops6(HidingBehaviour::Minimize, &ops, true, false);
    }

    /// Fullscreen → maximized in one step.
    #[test]
    fn rv6_random_sessions_fullscreen_back_hide(ops in proptest::collection::vec(op4(), 1..60)) {
        run_ops6(HidingBehaviour::Hide, &ops, false, true);
    }

    #[test]
    fn rv6_random_sessions_fullscreen_back_minimize(ops in proptest::collection::vec(op4(), 1..60)) {
        run_ops6(HidingBehaviour::Minimize, &ops, false, true);
    }
}

// --------------------------------------------------------------------------------------------
// Einzelfälle
// --------------------------------------------------------------------------------------------

/// RV5-1 (Niedrig, behoben): the everyday variant from attempt 5, now with the daemon's
/// deferral: the stacked, still maximized window is asked to leave the maximization while it is
/// hidden; the request is carried out only when Tessera shows it. Until then its reports say
/// "maximized" and must count as stale (the guard lasts while it is hidden).
#[test]
fn rv6_verify_stacked_maximized_window_after_restart_with_deferred_unmaximize() {
    let _defer = Rv6Defer::on();
    let mut h = Harness::single();
    let a = h.spawn(1, "a.exe");
    h.cmd("toggle-maximize").unwrap();
    rv4_report_state_changes(&mut h);
    let b = h.spawn(2, "b.exe");
    let c = h.spawn(3, "c.exe");
    h.click(c);
    h.cmd("stack left").unwrap();
    rv4_report_state_changes(&mut h);
    rv3_restart(&mut h, HidingBehaviour::Hide, &BTreeSet::new());
    h.click(b);
    h.cmd("toggle-maximize").unwrap();
    rv4_report_state_changes(&mut h);
    // Let time pass while `a` is hidden (far beyond the 400 ms guard); a title change of the
    // hidden window reports the stale "maximized".
    for _ in 0..5 {
        h.now += 3_000;
        let mut info = h.info(a);
        info.title.push('*');
        h.os.get_mut(&a).unwrap().info.title.clone_from(&info.title);
        h.event(Event::WindowTitleChanged(info));
    }
    assert!(h.os[&a].info.flags.maximized, "deferred: a is still maximized while hidden");
    h.click(c);
    h.cmd("cycle-stack next").unwrap();
    rv4_report_state_changes(&mut h);
    assert!(h.os[&a].visible);
    assert!(rv5_maximized_fills_monitor(&h, a), "a is maximized in a tile {:?}", h.rect(a));
    assert_eq!(h.wm.monitors()[0].workspaces[0].maximized, Some(b), "b keeps the marker");
    assert!(h.os[&b].info.flags.maximized);
}

/// The new code path `floating_target_rect`: a window that opens maximized and floats by rule
/// is left alone (no rule geometry); one that opens normal still gets it.
#[test]
fn rv6_verify_floating_window_opened_maximized_keeps_its_place() {
    let mut s = settings();
    s.rules.push(Rule {
        exe: Some(Matcher::Equals("float.exe".into())),
        geometry: Some(Geometry {
            x: Some(Length::Px(10)),
            y: Some(Length::Px(10)),
            width: Length::Px(300),
            height: Length::Px(200),
        }),
        ..Rule::default()
    });
    let mut h = Harness::new(s, vec![monitor("A", 0, 1000, 800)]);
    let f = h.spawn_with(1, "float.exe", |i| {
        i.flags.maximized = true;
        i.rect = Rect::new(0, 0, 1000, 800);
    });
    assert_eq!(h.rect(f), Rect::new(0, 0, 1000, 800), "the maximized floating window was moved");
    assert!(h.os[&f].info.flags.maximized);
    let g = h.spawn_with(2, "float.exe", |_| {});
    assert_eq!(h.rect(g), Rect::new(10, 10, 300, 200), "rule geometry for a normal window");
}

// --------------------------------------------------------------------------------------------
// Minimalfälle von run_ops6
// --------------------------------------------------------------------------------------------

fn rv6_op(op: Op) -> Op4 {
    Op4::Ext(Op3::Base(op))
}

/// Minimize-Modus mit zurückgestelltem Entmaximieren (nach 12 749 Fällen): Ein maximiertes
/// Fenster wird beim Abstecken seines Monitors verschoben und dabei versteckt (minimiert); der
/// Nutzer holt es über die Taskleiste zurück.
#[test]
fn rv6_case_minimize_deferred_unmaximize_monitor_gone_user_restore() {
    run_ops6(
        HidingBehaviour::Minimize,
        &[
            rv6_op(Op::Spawn(6)),
            Op4::Ext(Op3::NativeMaximize(6)),
            rv6_op(Op::Cmd(60)),
            rv6_op(Op::Spawn(0)),
            rv6_op(Op::Monitors(1)),
            rv6_op(Op::Spawn(0)),
            rv6_op(Op::Restore(6)),
        ],
        true,
        false,
    );
}

/// Minimize-Modus, Vollbild → maximiert (nach 153 426 Fällen): Ein maximiertes Fenster geht ins
/// Vollbild, sein Monitor wird abgesteckt, danach verlässt es das Vollbild wieder maximiert.
#[test]
fn rv6_case_minimize_fullscreen_back_after_monitor_gone() {
    run_ops6(
        HidingBehaviour::Minimize,
        &[
            rv6_op(Op::Spawn(6)),
            rv6_op(Op::DpiDrag(6)),
            rv6_op(Op::Spawn(0)),
            Op4::Ext(Op3::NativeMaximize(6)),
            rv6_op(Op::Fullscreen(6)),
            rv6_op(Op::Monitors(0)),
            rv6_op(Op::Fullscreen(6)),
        ],
        false,
        true,
    );
}

/// Hide-Modus, Vollbild → maximiert (nach 201 574 Fällen).
#[test]
fn rv6_case_hide_fullscreen_back_after_monitor_gone() {
    run_ops6(
        HidingBehaviour::Hide,
        &[
            rv6_op(Op::Spawn(3)),
            rv6_op(Op::Spawn(0)),
            Op4::Ext(Op3::NativeMaximize(3)),
            rv6_op(Op::Spawn(0)),
            rv6_op(Op::Spawn(0)),
            rv6_op(Op::AppShow(0)),
            Op4::Ext(Op3::NativeMaximize(1)),
            Op4::Ext(Op3::Reload),
            rv6_op(Op::Spawn(0)),
            rv6_op(Op::Fullscreen(3)),
            rv6_op(Op::Monitors(1)),
            rv6_op(Op::Fullscreen(3)),
        ],
        false,
        true,
    );
}

/// RV6-1, Hide-Modus (zweiter Lauf, nach 66 391 Fällen): Die Anwendung zeigt ihr von Tessera
/// verstecktes, maximiertes Fenster selbst wieder (`AppShow`); auch dann kommt kein `Show` von
/// Tessera, das zurückgestellte Entmaximieren läuft nicht.
#[test]
fn rv6_case_hide_deferred_unmaximize_app_show() {
    run_ops6(
        HidingBehaviour::Hide,
        &[
            rv6_op(Op::Spawn(2)),
            rv6_op(Op::Spawn(1)),
            rv6_op(Op::Spawn(9)),
            Op4::Ext(Op3::NativeMaximize(1)),
            rv6_op(Op::Cmd(64)),
            rv6_op(Op::DpiDrag(9)),
            rv6_op(Op::AppShow(1)),
        ],
        true,
        false,
    );
}

/// RV6-1, Minimize-Modus (zweiter Lauf, nach 261 993 Fällen): Neustart, danach holt der Nutzer
/// das Fenster zurück.
#[test]
fn rv6_case_minimize_deferred_unmaximize_restart_user_restore() {
    run_ops6(
        HidingBehaviour::Minimize,
        &[
            rv6_op(Op::Spawn(0)),
            rv6_op(Op::DpiDrag(0)),
            rv6_op(Op::Cmd(70)),
            rv6_op(Op::Cmd(70)),
            rv6_op(Op::Spawn(9)),
            rv6_op(Op::Fullscreen(0)),
            Op4::Ext(Op3::NativeMaximize(9)),
            rv6_op(Op::Spawn(10)),
            Op4::Ext(Op3::Restart),
            rv6_op(Op::Restore(9)),
        ],
        true,
        false,
    );
}

/// RV6-1 (Niedrig, neu; Minimize-Modus): der erste Minimalfall mit realistischer Zeit. Ein
/// maximiertes Fenster liegt (von Tessera minimiert) hinter einem anderen im Stapel; sein Monitor
/// wird abgesteckt. Tessera nimmt ihm den Marker und fordert es zum Entmaximieren auf; der Daemon
/// stellt das bis zu Tesseras nächstem `Show` zurück. Zwei Minuten später holt der Nutzer es über
/// die Taskleiste zurück: Ein `Show` von Tessera kommt nicht, das Fenster bleibt maximiert, und
/// weil der Wächter seit 4bcea24 so lange gilt, wie das Fenster versteckt ist, hält der Kern die
/// Meldung „maximiert“ für veraltet und schiebt es in seine Kachel. Vor 4bcea24 war der Wächter
/// nach 400 ms abgelaufen; die Meldung beim Zurückholen gab dem Fenster den Marker.
#[test]
fn rv6_minimize_hiding_user_restores_released_maximized_window_later() {
    let _defer = Rv6Defer::on();
    let mut h = Harness::new(
        property_settings(HidingBehaviour::Minimize),
        vec![monitor("A", 0, 1000, 800), monitor("B", 1000, 1000, 800)],
    );
    for op in [Op::Spawn(6)] {
        run_one(&mut h, &op);
    }
    run_ops6_step_native_maximize(&mut h, 6);
    for op in [Op::Cmd(60), Op::Spawn(0), Op::Monitors(1)] {
        run_one(&mut h, &op);
        rv4_report_state_changes(&mut h);
    }
    let a = w(7);
    assert!(h.os[&a].minimized && h.os[&a].info.flags.maximized, "a is hidden and still maximized (deferred)");
    h.now += 120_000;
    run_one(&mut h, &Op::Restore(6));
    rv4_report_state_changes(&mut h);
    assert!(h.os[&a].visible && !h.os[&a].minimized);
    assert!(
        rv5_maximized_fills_monitor(&h, a),
        "a is natively maximized but sits in a tile {:?} (marker {:?})",
        h.rect(a),
        h.wm.monitors()[0].workspaces[h.wm.monitors()[0].focused_workspace].maximized,
    );
}

fn run_ops6_step_native_maximize(h: &mut Harness, n: u8) {
    let id = w(u64::from(n) + 1);
    let r = h.rect(id);
    let m = rv3_monitor_rect_of(h, &r).unwrap_or(r);
    let o = h.os.get_mut(&id).unwrap();
    o.info.flags.maximized = true;
    o.info.rect = m;
    let info = h.info(id);
    h.event(Event::WindowStateChanged(info));
}

/// Verifikation: Ein gestapeltes, verstecktes maximiertes Fenster, das nicht vorn liegt, wird
/// nicht zum Entmaximieren aufgefordert (`sync_maximized` betrachtet nur die vorderen Fenster);
/// holt der Nutzer es zurück, bekommt es den Marker.
#[test]
fn rv6_minimize_hiding_user_restores_hidden_maximized_window_later() {
    let _defer = Rv6Defer::on();
    let mut h = Harness::new(property_settings(HidingBehaviour::Minimize), vec![monitor("A", 0, 1000, 800)]);
    let a = h.spawn(1, "a.exe");
    h.cmd("toggle-maximize").unwrap();
    rv4_report_state_changes(&mut h);
    let b = h.spawn(2, "b.exe");
    let c = h.spawn(3, "c.exe");
    h.click(c);
    h.cmd("stack left").unwrap();
    rv4_report_state_changes(&mut h);
    assert!(h.os[&a].minimized && h.os[&a].info.flags.maximized, "a is hidden (minimized) and maximized");
    rv3_restart(&mut h, HidingBehaviour::Minimize, &BTreeSet::new());
    h.click(b);
    h.cmd("toggle-maximize").unwrap();
    rv4_report_state_changes(&mut h);
    // Minutes later the user clicks a's taskbar button.
    h.now += 120_000;
    h.user_restore(a);
    rv4_report_state_changes(&mut h);
    assert!(h.os[&a].visible && !h.os[&a].minimized);
    assert!(
        rv5_maximized_fills_monitor(&h, a),
        "a is natively maximized but sits in a tile {:?} (marker {:?}, a maximized {})",
        h.rect(a),
        h.wm.monitors()[0].workspaces[0].maximized,
        h.os[&a].info.flags.maximized
    );
}
