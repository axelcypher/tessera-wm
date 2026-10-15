//! Review of phase 8 (community rules), attempt 4: before/after measurements of the reviewer
//! (`docs/reviews/phase-8-attempt-4.md`). Only interfaces that exist before (`7d197cb^`) and
//! after (`7d197cb`) the reviewed commit, so the same file runs on both:
//!
//! ```text
//! copy to crates/daemon/tests/review_p8a4_measure.rs, then
//! REVIEW_ASC=<applications.json> cargo test -p tessera-daemon --release --test review_p8a4_measure \
//!     -- --nocapture --test-threads 1
//! ```

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::print_stdout, clippy::cast_precision_loss)]

use std::sync::Arc;
use std::time::{Duration, Instant};

use tessera_config::community;
use tessera_core::WindowInfo;
use tessera_core::rules::{Matcher, Pattern, Rule, RuleAction, RuleSet, WorkspaceRef};

fn win(exe: &str, class: &str, title: &str) -> WindowInfo {
    WindowInfo {
        exe: exe.into(),
        class: class.into(),
        title: title.into(),
        path: format!(r"C:\Program Files\App\{exe}"),
        ..WindowInfo::default()
    }
}

fn eq(v: &str) -> Option<Matcher> {
    Some(Matcher::Equals(v.into()))
}

fn ws(name: &str) -> Option<WorkspaceRef> {
    Some(WorkspaceRef::Name(name.into()))
}

/// Median of `runs` timings of `n` calls of `f`, per call.
fn per_call(runs: usize, n: u32, mut f: impl FnMut()) -> Duration {
    let mut t: Vec<Duration> = (0..runs)
        .map(|_| {
            let s = Instant::now();
            for _ in 0..n {
                f();
            }
            s.elapsed() / n
        })
        .collect();
    t.sort();
    t[runs / 2]
}

#[test]
fn measure_before_after() {
    let Ok(path) = std::env::var("REVIEW_ASC") else {
        println!("REVIEW_ASC not set; skipped");
        return;
    };
    let text = std::fs::read_to_string(path).unwrap();
    let compile = per_call(5, 5, || {
        std::hint::black_box(community::compile(&text, &[]).unwrap());
    });
    println!("compile the real file: {compile:?}");
    let c = community::compile(&text, &[]).unwrap();
    let placed: Vec<Rule> = ["idea64.exe", "Code.exe", "firefox.exe", "Spotify.exe", "Discord.exe", "Photoshop.exe"]
        .iter()
        .map(|e| Rule { exe: eq(e), workspace: ws("x"), ..Rule::default() })
        .chain((0..14).map(|i| Rule { exe: eq(&format!("app{i}.exe")), workspace: ws("x"), ..Rule::default() }))
        .collect();
    let covering = vec![Rule {
        exe: eq("idea64.exe"),
        class: eq("SunAwtDialog"),
        action: Some(RuleAction::Float),
        ..Rule::default()
    }];
    let migrated = c.converted.rules.clone();
    let windows = [
        win("explorer.exe", "CabinetWClass", "Downloads"),
        win("WindowsTerminal.exe", "CASCADIA_HOSTING_WINDOW_CLASS", "PowerShell"),
        win("Code.exe", "Chrome_WidgetWin_1", "rules.rs - Visual Studio Code"),
        win("idea64.exe", "SunAwtDialog", "Settings"),
        win("Photoshop.exe", "PSDialogBoxSave", "Save As"),
        win("Zoom.exe", "ZPPTMainFrmWndClassEx", "Zoom"),
    ];
    for (label, user) in [
        ("no rules of yours", Vec::new()),
        ("20 placements", placed.clone()),
        ("a covering rule", covering),
        ("migrated file", migrated.clone()),
    ] {
        let rs = RuleSet::with_base(Arc::clone(&c.layer), &user).unwrap();
        let mut line = format!("evaluate, {label} ({} rules):", rs.len());
        for w in &windows {
            let d = per_call(7, 20_000, || {
                std::hint::black_box(rs.evaluate(std::hint::black_box(w)));
            });
            line.push_str(&format!(" {}={d:?}", w.exe));
        }
        println!("{line}");
    }
    // Compiling configured rules (on every configuration reload, on the manager thread).
    let regexes: Vec<Rule> = (0..200)
        .map(|i| Rule {
            exe: eq(&format!("app{i}.exe")),
            title: Some(Matcher::Pattern(Pattern {
                regex: Some(format!(r"^Project {i} - (Foo|Bar|Baz)( \[[^\]]*\])?( - \w+){{0,3}}$")),
                ..Pattern::default()
            })),
            workspace: ws("x"),
            ..Rule::default()
        })
        .collect();
    for (label, user) in [("migrated file", &migrated), ("200 rules with a title regex", &regexes)] {
        let d = per_call(5, 5, || {
            std::hint::black_box(RuleSet::compile(user).unwrap());
        });
        println!("compile configured rules, {label}: {d:?}");
    }
    let mut hundred: Vec<String> = c
        .converted
        .rules
        .iter()
        .filter_map(|r| match &r.exe {
            Some(Matcher::Equals(e)) => Some(e.clone()),
            _ => None,
        })
        .collect();
    hundred.sort();
    hundred.dedup();
    let hundred: Vec<Rule> =
        hundred.iter().take(100).map(|e| Rule { exe: eq(e), workspace: ws("x"), ..Rule::default() }).collect();
    for (label, user) in [("100 placements", &hundred), ("migrated file", &migrated)] {
        let set = RuleSet::compile(user).unwrap();
        let d = per_call(3, 1, || {
            std::hint::black_box(c.overridden_by(&set));
        });
        println!("overridden_by, {label}: {d:?} ({} listed)", c.overridden_by(&set).len());
    }
}
