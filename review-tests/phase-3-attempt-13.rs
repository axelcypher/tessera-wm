// Review phase 3, attempt 13 (addendum: transparency without lasting layering, desktop icons on
// the raised desktop; also phase 5: nebula brightness).
//
// The file holds four groups of tests as macros; each group is run at its own place (the tests
// need private items of those modules). To run a group, append the two lines to the file named
// and run the command; revert afterwards.
//
// * worker:  `crates/daemon/src/win/worker.rs`, inside `mod tests` (before its closing brace):
//            `include!("../../../../review-tests/phase-3-attempt-13.rs"); p3v13_worker!();`
//            `cargo +1.97.0 test -p tessera-daemon --lib p3v13_`
// * icons:   `crates/daemon/src/win/icons.rs`, inside `mod tests`:
//            `include!("../../../../review-tests/phase-3-attempt-13.rs"); p3v13_icons!();`
// * sim:     end of `crates/daemon/src/manager/sim.rs`:
//            `include!("../../../../review-tests/phase-3-attempt-13.rs"); p3v13_sim!();`
// * fx:      end of `crates/fx/src/win/brightness_tests.rs`:
//            `include!("../../../../review-tests/phase-3-attempt-13.rs"); p3v13_fx!();`
//            `cargo +1.97.0 test -p tessera-fx --lib p3v13_ -- --nocapture`

#[allow(unused_macros)]
macro_rules! p3v13_worker {
    () => {
        /// P3v13-N1 (red): a window that did not answer at the stop is opaque but still layered
        /// (`make_opaque` sets alpha 255 before the ping) and stays in the recovery list. The
        /// next start's `ResetAlpha` sees alpha 255 and leaves it layered for good, so the
        /// flicker the change fixes stays for that window (and it gets no transparency again:
        /// `set_alpha` takes it for a window that uses layering itself).
        #[test]
        fn p3v13_bug_window_unresponsive_at_the_stop_stays_layered_after_the_next_start() {
            let _gui = crate::win::gdi_test_lock();
            let w = TestWindow::new(WINDOW_EX_STYLE(0));
            let mut old = HashSet::new();
            assert!(set_alpha(&mut old, w.raw(), Some(110)));
            // The stop: `make_opaque` makes it opaque, the ping fails, the process ends.
            // SAFETY: attributes of our own window.
            unsafe { SetLayeredWindowAttributes(w.0, COLORREF(0), 255, LWA_ALPHA) }.unwrap();
            drop(old);
            // The next start resets the listed window.
            let mut new = HashSet::new();
            assert!(reset_alpha(&mut new, w.raw()));
            assert!(!w.layered(), "the window Tessera left layered should lose the style");
        }

        /// Removing the layered style keeps every other extended style of the window.
        #[test]
        fn p3v13_ok_unlayering_keeps_the_other_extended_styles() {
            use windows::Win32::UI::WindowsAndMessaging::{WS_EX_TOOLWINDOW, WS_EX_TOPMOST};
            let _gui = crate::win::gdi_test_lock();
            let w = TestWindow::new(WS_EX_TOOLWINDOW | WS_EX_TOPMOST);
            // SAFETY: style query on our own window.
            let before = unsafe { GetWindowLongPtrW(w.0, GWL_EXSTYLE) };
            let mut layered = HashSet::new();
            for i in 0..20u8 {
                assert!(set_alpha(&mut layered, w.raw(), Some(100 + i)));
                assert!(set_alpha(&mut layered, w.raw(), None));
            }
            // SAFETY: style query on our own window.
            let after = unsafe { GetWindowLongPtrW(w.0, GWL_EXSTYLE) };
            assert_eq!(before, after);
            assert!(layered.is_empty());
        }

        /// A window that a crashed instance left translucent and that becomes the focus target
        /// before the reset ran: `Alpha(None)` alone leaves it (not adopted), the queued
        /// `ResetAlpha` finishes the job. With the order reversed (reset first) it ends the same.
        #[test]
        fn p3v13_ok_reset_and_focus_in_either_order() {
            let _gui = crate::win::gdi_test_lock();
            let a = TestWindow::left_translucent(110);
            let mut layered = HashSet::new();
            assert!(set_alpha(&mut layered, a.raw(), None));
            assert!(a.layered(), "unknown windows are not touched");
            assert!(reset_alpha(&mut layered, a.raw()));
            assert!(!a.layered());
            let b = TestWindow::left_translucent(110);
            assert!(reset_alpha(&mut layered, b.raw()));
            assert!(set_alpha(&mut layered, b.raw(), Some(90)));
            assert_eq!(b.alpha(), Some(90));
            assert!(set_alpha(&mut layered, b.raw(), None));
            assert!(!b.layered());
        }
    };
}

#[allow(unused_macros)]
macro_rules! p3v13_icons {
    () => {
        /// Explorer resets the host's alpha (display change, `TaskbarCreated`): the look read
        /// back follows the window, the next look sets the alpha again, and full opacity then
        /// leaves nothing in the recovery list.
        #[test]
        fn p3v13_ok_explorer_resets_the_host_alpha() {
            let _gui = crate::win::gdi_test_lock();
            let (host, view) = TestWindow::desktop(255, false);
            let (mut icons, tx, rx) = icon_view();
            assert!(icons.set_alpha(view.0, 51, 200, &tx));
            // SAFETY: attributes of our own window (Explorer's reset).
            unsafe { SetLayeredWindowAttributes(host.0, COLORREF(0), 255, LWA_ALPHA) }.unwrap();
            assert_eq!(opacity(view.0), 255);
            assert!(icons.set_alpha(view.0, 51, 200, &tx));
            assert_eq!(host.alpha(), Some(51));
            // SAFETY: as above.
            unsafe { SetLayeredWindowAttributes(host.0, COLORREF(0), 255, LWA_ALPHA) }.unwrap();
            assert!(icons.set_alpha(view.0, 255, 200, &tx));
            icons.publish();
            assert_eq!(changes(&icons.published), IconChanges::default());
            assert!(!unsupported(&rx));
        }

        /// The desktop changes under a running instance (the host becomes layered): Tessera's own
        /// layering of the view is removed first and the opacity moves to the host; when the host
        /// is no longer layered, the view carries it again.
        #[test]
        fn p3v13_ok_the_host_becomes_layered_and_plain_again() {
            let _gui = crate::win::gdi_test_lock();
            let host = TestWindow::new(w!("SHELLDLL_DefView"), WINDOW_EX_STYLE(0), None);
            let view = TestWindow::new(w!("TesseraIconsTestView"), WINDOW_EX_STYLE(0), Some(&host));
            let (mut icons, tx, rx) = icon_view();
            assert!(icons.set_alpha(view.0, 51, 200, &tx));
            assert!(view.layered());
            // SAFETY: style and attributes of our own window.
            unsafe {
                let ex = GetWindowLongPtrW(host.0, GWL_EXSTYLE);
                SetWindowLongPtrW(host.0, GWL_EXSTYLE, ex | WS_EX_LAYERED.0 as isize);
                SetLayeredWindowAttributes(host.0, COLORREF(0), 255, LWA_ALPHA).unwrap();
            }
            assert!(icons.set_alpha(view.0, 51, 200, &tx));
            assert!(!view.layered());
            assert_eq!(host.alpha(), Some(51));
            // SAFETY: style of our own window.
            unsafe {
                let ex = GetWindowLongPtrW(host.0, GWL_EXSTYLE);
                SetWindowLongPtrW(host.0, GWL_EXSTYLE, ex & !(WS_EX_LAYERED.0 as isize));
            }
            assert!(icons.set_alpha(view.0, 51, 200, &tx));
            assert!(view.layered());
            assert_eq!(view.alpha(), Some(51));
            assert!(icons.set_alpha(view.0, 255, 200, &tx));
            assert!(!view.layered());
            assert!(!unsupported(&rx));
        }

        /// Holds today's behaviour: with Tessera's state lost while the host keeps its alpha (a
        /// new view inside the same host), a first look at full opacity leaves the host
        /// translucent (it counts as the shell's alpha).
        #[test]
        fn p3v13_info_lost_state_leaves_the_host_translucent() {
            let _gui = crate::win::gdi_test_lock();
            let (host, view) = TestWindow::desktop(255, false);
            let (mut icons, tx, _rx) = icon_view();
            assert!(icons.set_alpha(view.0, 51, 200, &tx));
            let (mut fresh, tx2, _rx2) = icon_view();
            assert!(fresh.set_alpha(view.0, 255, 200, &tx2));
            assert_eq!(host.alpha(), Some(51));
        }
    };
}

#[allow(unused_macros)]
macro_rules! p3v13_sim {
    () => {
        /// P3v13-N1 in the simulation (red): a translucent window stops responding, Tessera
        /// stops (the window ends opaque but layered, listed), starts again, the window answers
        /// again; at the next stop it is still layered.
        #[test]
        fn p3v13_bug_sim_window_unresponsive_at_the_stop_stays_layered() {
            let steps = [
                Step::Spawn { slot: 0, kind: Kind::App, variant: 2, share: None },
                Step::Spawn { slot: 1, kind: Kind::App, variant: 2, share: None },
                Step::Settle,
                Step::Click(1),
                Step::Settle,
                Step::Hang(0),
                Step::Stop,
                Step::Hang(0),
                Step::Settle,
                Step::Click(0),
                Step::Settle,
                Step::Stop,
            ];
            run_session(HidingBehaviour::Hide, &[], &steps);
        }
    };
}

#[allow(unused_macros)]
macro_rules! p3v13_fx {
    () => {
        /// Mean luminances of `b` with `overrides` at `size` at the given times.
        fn p3v13_means(
            gpu: &Gpu,
            cache: &ShaderCache,
            b: &'static crate::package::builtin::BuiltinPackage,
            overrides: &[(&str, f64)],
            size: (u32, u32),
            times: &[f32],
        ) -> Vec<Vec<u8>> {
            let package = Package::load_builtin(b);
            let program = package.program();
            let source = program.source.as_ref().unwrap();
            let compiled = cache.compile(&source.text, PIXEL_TARGET, Some(source), false).unwrap();
            let ps = gpu.pixel_shader(&compiled.bytecode).unwrap();
            let specs = package.manifest.as_ref().map(|m| m.params.clone()).unwrap_or_default();
            let layer: BTreeMap<String, ParamValue> =
                overrides.iter().map(|(k, v)| ((*k).to_owned(), ParamValue::Number(*v))).collect();
            let packed = params::resolve(&specs, &[("test", &layer)]).packed();
            let target = gpu.render_texture(size.0, size.1).unwrap();
            times
                .iter()
                .map(|t| {
                    let mut c = constants(0, size, &packed, None);
                    c.time = *t;
                    gpu.draw_program(&target.rtv, size.0, size.1, &ps, &Default::default(), &c).unwrap();
                    gpu.read_pixels(&target).unwrap()
                })
                .collect()
        }

        fn p3v13_ratio(frames: &[Vec<u8>]) -> (f64, f64) {
            let means: Vec<f64> = frames.iter().map(|f| mean_luminance(f)).collect();
            let mean = means.iter().sum::<f64>() / means.len() as f64;
            let max = means.iter().copied().fold(f64::MIN, f64::max);
            let min = means.iter().copied().fold(f64::MAX, f64::min);
            let var = means.iter().map(|m| (m - mean).powi(2)).sum::<f64>() / means.len() as f64;
            (max / min, var.sqrt() / mean)
        }

        fn p3v13_nebula_with(shader: String) -> &'static crate::package::builtin::BuiltinPackage {
            let b = WALLPAPERS.iter().find(|b| b.name == "nebula").unwrap();
            let shader: &'static str = Box::leak(shader.into_boxed_str());
            let files: &'static [(&'static str, &'static str)] = Box::leak(Box::new([("shader.hlsl", shader)]));
            Box::leak(Box::new(crate::package::builtin::BuiltinPackage {
                kind: b.kind,
                name: b.name,
                manifest: b.manifest,
                files,
            }))
        }

        /// The guard has teeth: the shader before `226c6a2` fails its limits (ratio 1.6,
        /// spread 9 %) with `scale = 1.5`.
        #[test]
        fn p3v13_ok_the_old_nebula_fails_the_guard() {
            let out = std::process::Command::new("git")
                .args(["show", "c6b8807:crates/fx/assets/wallpapers/nebula/shader.hlsl"])
                .current_dir(env!("CARGO_MANIFEST_DIR"))
                .output()
                .unwrap();
            assert!(out.status.success());
            let old = p3v13_nebula_with(String::from_utf8_lossy(&out.stdout).into_owned());
            let (cache, dir) = temp_cache("p3v13-old-nebula");
            let gpu = Gpu::warp(&cache).unwrap();
            let times: Vec<f32> = (0..=120u16).map(|s| f32::from(s) * 5.0).collect();
            let (ratio, spread) = p3v13_ratio(&p3v13_means(&gpu, &cache, old, &[("scale", 1.5)], (258, 108), &times));
            println!("old nebula, scale 1.5: ratio {ratio:.2}, spread {:.1} %", spread * 100.0);
            assert!(ratio > 1.6 || spread > 0.09);
            let _ = std::fs::remove_dir_all(dir);
        }

        /// The edges of the parameters: the largest clouds (`scale = 0.5`), the highest speed,
        /// a slow speed, over ten minutes; and late in the 4 h cycle (precision).
        #[test]
        fn p3v13_ok_brightness_at_the_edges_of_the_parameters() {
            let b = WALLPAPERS.iter().find(|b| b.name == "nebula").unwrap();
            let (cache, dir) = temp_cache("p3v13-edges");
            let gpu = Gpu::warp(&cache).unwrap();
            let mut worst = Vec::new();
            for (label, overrides, start) in [
                ("scale 0.5", vec![("scale", 0.5)], 0.0f32),
                ("scale 1.0", vec![("scale", 1.0)], 0.0),
                ("scale 8.0", vec![("scale", 8.0)], 0.0),
                ("speed 5, scale 1.5", vec![("speed", 5.0), ("scale", 1.5)], 0.0),
                ("speed 0.25, scale 1.5", vec![("speed", 0.25), ("scale", 1.5)], 0.0),
                ("scale 1.5, late in the cycle", vec![("scale", 1.5)], 13_700.0),
            ] {
                let times: Vec<f32> = (0..=120u16).map(|s| start + f32::from(s) * 5.0).collect();
                let (ratio, spread) = p3v13_ratio(&p3v13_means(&gpu, &cache, b, &overrides, (258, 108), &times));
                println!("{label}: ratio {ratio:.2}, spread {:.1} %", spread * 100.0);
                worst.push((label, ratio));
            }
            let _ = std::fs::remove_dir_all(dir);
            assert!(worst.iter().all(|(_, r)| *r < 2.0), "{worst:?}");
        }

        /// The 4 h wrap of `time`: at speed 1 the picture just before the wrap continues into the
        /// one at 0; at speed 1.25 (allowed, step 0.05) it jumps.
        #[test]
        fn p3v13_info_the_wrap_of_time() {
            let b = WALLPAPERS.iter().find(|b| b.name == "nebula").unwrap();
            let (cache, dir) = temp_cache("p3v13-wrap");
            let gpu = Gpu::warp(&cache).unwrap();
            let wrap = 14_400.0f32;
            for speed in [1.0, 1.25, 0.3] {
                let o = [("speed", speed), ("scale", 1.5)];
                let f = p3v13_means(&gpu, &cache, b, &o, (258, 108), &[wrap - 1.0 / 24.0, 0.0, 1.0 / 24.0]);
                let across = mean_change(&f[0], &f[1]);
                let normal = mean_change(&f[1], &f[2]);
                println!("speed {speed}: change across the wrap {across:.2} levels, one frame later {normal:.2}");
            }
            let _ = std::fs::remove_dir_all(dir);
        }
    };
}
