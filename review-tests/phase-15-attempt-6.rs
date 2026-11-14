// Review phase 15, attempt 6 (Nachtrag): app groups (`apps`) in the rule engine (`d08fff5`) and on
// the App rules page (`732a38f`).
//
// Runs like `phase-15-attempt-5.rs` as an integration test of a scratch crate outside the
// workspace (shares the workspace's `Cargo.lock` and target directory):
//
//     [[test]]
//     name = "phase15v6"
//     path = "<repo>/review-tests/phase-15-attempt-6.rs"
//
// `p15v6_ok_*`: behaviour the review confirms. `p15v6_bug_*`: findings (fail on purpose).
// The page itself (`ui/rules_page.rs`) is private to `tessera-settings`; its rendering was checked
// by reading the code and by the crate's own headless tests.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use tessera_config::{Severity, parse_str, validate};
use tessera_core::rules::{AppMatch, Rule, RuleAction, RuleError, RuleOutcome, RuleSet, WorkspaceRef};
use tessera_core::window::{WindowFlags, WindowInfo};
use tessera_settings::app_rules;
use toml::{Table, Value};

fn parse(text: &str) -> Vec<Rule> {
    parse_str(text, "test").unwrap_or_else(|e| panic!("{e}\n{text}")).rules.clone()
}

fn set(text: &str) -> RuleSet {
    RuleSet::compile(&parse(text)).unwrap()
}

fn win(exe: &str, class: &str, title: &str) -> WindowInfo {
    WindowInfo {
        exe: exe.into(),
        class: class.into(),
        title: title.into(),
        path: format!(r"C:\Apps\{exe}"),
        flags: WindowFlags { visible: true, caption: true, resizable: true, ..WindowFlags::default() },
        ..WindowInfo::default()
    }
}

fn ws(name: &str) -> Option<WorkspaceRef> {
    let r: Rule = toml::from_str(&format!("exe = \"x\"\nworkspace = \"{name}\"")).unwrap();
    r.workspace
}

fn outcome(o: RuleOutcome) -> String {
    format!("{:?}", RuleOutcome { matched: Vec::new(), ..o })
}

fn rules_of(text: &str) -> Vec<Value> {
    let doc: Table = toml::from_str(text).unwrap();
    doc.get("rules").and_then(Value::as_array).cloned().unwrap_or_default()
}

fn to_rules(rules: &[Value]) -> Result<Vec<Rule>, String> {
    let mut doc = Table::new();
    doc.insert("rules".into(), Value::Array(rules.to_vec()));
    let text = toml::to_string(&doc).unwrap();
    parse_str(&text, "test").map(|c| c.rules.clone()).map_err(|e| format!("{e}\n{text}"))
}

const ACTIONS: [Option<&str>; 5] = [None, Some("tile"), Some("float"), Some("ignore"), Some("manage")];

fn action_line(a: Option<&str>) -> String {
    a.map(|a| format!("action = \"{a}\"\n")).unwrap_or_default()
}

fn act(a: &str) -> RuleAction {
    match a {
        "tile" => RuleAction::Tile,
        "float" => RuleAction::Float,
        "ignore" => RuleAction::Ignore,
        _ => RuleAction::Manage,
    }
}

/// The app's own rule wins over its group in every key, before or after it in the file: its
/// action replaces the group's (also an `ignore` and a `manage`); keys it does not set come from
/// the group.
#[test]
fn p15v6_ok_own_rule_wins_regardless_of_order() {
    let w = win("a.exe", "Main", "t");
    for g in ACTIONS {
        for own in ACTIONS {
            let group = format!(
                "[[rules]]\napps = [\"b.exe\", \"A.EXE\"]\n{}workspace = \"1\"\nborder = false\n",
                action_line(g)
            );
            let mine = format!("[[rules]]\nexe = \"a.exe\"\n{}workspace = \"2\"\n", action_line(own));
            for text in [format!("{group}{mine}"), format!("{mine}{group}")] {
                let o = set(&text).evaluate(&w);
                let want = own.or(g).map(act);
                assert_eq!(o.action, want, "{text}");
                assert_eq!(o.forced, want == Some(RuleAction::Manage), "{text}");
                assert_eq!((o.workspace.clone(), o.border), (ws("2"), false), "{text}");
            }
        }
    }
}

/// Groups among themselves: file order key by key, an `ignore` of one group wins.
#[test]
fn p15v6_ok_groups_among_themselves() {
    let g1 = "[[rules]]\napps = [\"a.exe\"]\naction = \"tile\"\nworkspace = \"1\"\n";
    let g2 = "[[rules]]\napps = [\"a.exe\", \"b.exe\"]\naction = \"float\"\nworkspace = \"2\"\n";
    let w = win("a.exe", "Main", "t");
    let o = set(&format!("{g1}{g2}")).evaluate(&w);
    assert_eq!((o.action, o.workspace), (Some(RuleAction::Float), ws("2")));
    let o = set(&format!("{g2}{g1}")).evaluate(&w);
    assert_eq!((o.action, o.workspace), (Some(RuleAction::Tile), ws("1")));
    let ig = "[[rules]]\napps = [\"a.exe\"]\naction = \"ignore\"\n";
    for text in [format!("{ig}{g2}"), format!("{g2}{ig}")] {
        assert_eq!(set(&text).evaluate(&w).action, Some(RuleAction::Ignore), "{text}");
    }
}

/// A variant of the group gives way to the app's own action (the own rule wins in every key),
/// but applies where the own rule sets no action.
#[test]
fn p15v6_ok_group_variant_and_own_rule() {
    let group = "[[rules]]\napps = [\"a.exe\", \"b.exe\"]\naction = \"tile\"\n\
                 [[rules.windows]]\ntitle = { contains = \"Call\" }\naction = \"float\"\n";
    let call = win("a.exe", "Main", "Call with x");
    let o = set(&format!("[[rules]]\nexe = \"a.exe\"\nworkspace = \"3\"\n{group}")).evaluate(&call);
    assert_eq!((o.action, o.workspace), (Some(RuleAction::Float), ws("3")));
    let o = set(&format!("[[rules]]\nexe = \"a.exe\"\naction = \"tile\"\n{group}")).evaluate(&call);
    assert_eq!(o.action, Some(RuleAction::Tile));
    assert_eq!(set(group).evaluate(&win("b.exe", "M", "Call")).action, Some(RuleAction::Float));
}

/// `windows_match = "first"` with two apps of a group that both match the window: only the first
/// matching variant applies, as for the same rule with one app.
#[test]
fn p15v6_ok_windows_match_first() {
    let variants = "windows_match = \"first\"\naction = \"tile\"\n\
                    [[rules.windows]]\ntitle = \"x\"\nworkspace = \"5\"\naction = \"float\"\n\
                    [[rules.windows]]\nclass = \"C\"\nworkspace = \"6\"\naction = \"ignore\"\n";
    let group = set(&format!("[[rules]]\napps = [\"a.exe\", {{ exe = \"a.exe\", class = \"C\" }}]\n{variants}"));
    let single = set(&format!("[[rules]]\nexe = \"a.exe\"\n{variants}"));
    for (class, title) in [("C", "x"), ("C", "y"), ("D", "x"), ("D", "y")] {
        let w = win("a.exe", class, title);
        assert_eq!(outcome(group.evaluate(&w)), outcome(single.evaluate(&w)), "{class} {title}");
    }
    let o = group.evaluate(&win("a.exe", "C", "x"));
    assert_eq!((o.action, o.workspace), (Some(RuleAction::Float), ws("5")));
}

/// Community layer: a group lifts an `ignore` of a whole application of its apps, not a narrow
/// one; the reason names the group's entry.
#[test]
fn p15v6_ok_community_layering_and_origins() {
    let base = parse(
        "[[rules]]\nname = \"A\"\nexe = \"a.exe\"\naction = \"ignore\"\n\
         [[rules]]\nname = \"B\"\nexe = \"b.exe\"\nclass = \"Dlg\"\naction = \"ignore\"\n",
    );
    let mine = parse(
        "[[rules]]\nexe = \"z.exe\"\naction = \"float\"\n\
         [[rules]]\napps = [\"a.exe\", \"b.exe\"]\naction = \"tile\"\n",
    );
    let rs = RuleSet::compile_layered(&base, &mine).unwrap();
    assert_eq!(rs.evaluate(&win("a.exe", "Main", "t")).action, Some(RuleAction::Tile));
    let o = rs.evaluate(&win("b.exe", "Dlg", "t"));
    assert_eq!(o.action, Some(RuleAction::Ignore));
    let d = rs.decide(&o.matched);
    assert_eq!(d.kept.len(), 1, "{d:?}");
    let (base_layer, origin) = rs.origin(d.kept[0].1).unwrap();
    assert!(!base_layer);
    assert_eq!(origin.path("rules"), "rules[1]", "the configured index, although compiled first");
    // A group variant names its variant.
    let rs = set("[[rules]]\nexe = \"z.exe\"\n[[rules]]\napps = [\"a.exe\"]\n[[rules.windows]]\ntitle = \"x\"\nborder = false\n");
    let o = rs.evaluate(&win("a.exe", "M", "x"));
    let paths: Vec<String> = o.matched.iter().map(|&i| rs.origin(i).unwrap().1.path("rules")).collect();
    assert_eq!(paths, ["rules[1]", "rules[1].windows[0]"]);
}

/// The limit of 64 counts every app, and every app again for each variant.
#[test]
fn p15v6_ok_cap_of_64() {
    let group = |n: usize, variant: bool| {
        let apps: Vec<String> = (0..n).map(|k| format!("\"a{k}.exe\"")).collect();
        let v = if variant { "[[rules.windows]]\ntitle = \"x\"\nborder = false\n" } else { "" };
        format!("[[rules]]\napps = [{}]\naction = \"tile\"\n{v}", apps.join(", "))
    };
    assert!(RuleSet::compile(&parse(&group(64, false))).is_ok());
    assert!(matches!(
        RuleSet::compile(&parse(&group(65, false))),
        Err(RuleError::TooManyAlternatives { index: 0, .. })
    ));
    assert!(RuleSet::compile(&parse(&group(32, true))).is_ok());
    assert!(RuleSet::compile(&parse(&group(33, true))).is_err());
    let cfg = parse_str(&group(65, false), "t").unwrap();
    let e: Vec<String> =
        validate(&cfg).into_iter().filter(|d| d.severity == Severity::Error).map(|d| d.to_string()).collect();
    assert!(e.len() == 1 && e[0].contains("rules[0]"), "{e:?}");
}

/// Errors keep the configured index; a later broken single rule is still found.
#[test]
fn p15v6_ok_errors() {
    let r = parse("[[rules]]\nexe = \"z.exe\"\n[[rules]]\napps = [\"a.exe\"]\nclass = \"C\"\n");
    assert!(matches!(RuleSet::compile(&r), Err(RuleError::GroupWithConditions { index: 1, .. })));
    let r = parse("[[rules]]\nexe = \"z.exe\"\n[[rules]]\nname = \"G\"\napps = [\"a.exe\", { match = \"any\" }]\n");
    let e = RuleSet::compile(&r).unwrap_err();
    assert!(matches!(e, RuleError::EmptyApp { index: 1, app: 1, .. }), "{e:?}");
    assert!(e.to_string().contains("rule 1 (G)"), "{e}");
}

/// A runtime rule (komorebi's `float-rule` and friends) comes after the configured ones: it beats
/// a group's `ignore`, but not the `ignore` of a single-app rule. Recorded for the report.
#[test]
fn p15v6_ok_runtime_rule_after_a_group() {
    let float: Rule = toml::from_str("exe = \"a.exe\"\naction = \"float\"").unwrap();
    let mut rs = set("[[rules]]\napps = [\"a.exe\"]\naction = \"ignore\"\n");
    rs.push(&float).unwrap();
    assert_eq!(rs.evaluate(&win("a.exe", "M", "t")).action, Some(RuleAction::Float));
    let mut rs = set("[[rules]]\nexe = \"a.exe\"\naction = \"ignore\"\n");
    rs.push(&float).unwrap();
    assert_eq!(rs.evaluate(&win("a.exe", "M", "t")).action, Some(RuleAction::Ignore));
}

/// Apps as plain strings and tables survive the TOML round trip of the engine type and of the
/// settings helpers.
#[test]
fn p15v6_ok_member_round_trip() {
    let r = &parse(
        "[[rules]]\napps = [\"a.exe\", { exe = \"b.exe\" }, { exe = { contains = \"c\" }, class = \"X\", match = \"any\", title = \"t\" }]\n",
    )[0];
    assert!(matches!(r.apps[0], AppMatch::Exe(_)));
    assert!(matches!(r.apps[1], AppMatch::Conditions(_)), "a table stays a table");
    let text = toml::to_string(r).unwrap();
    let back: Rule = toml::from_str(&text).unwrap();
    assert_eq!(&back, r, "{text}");

    for m in rules_of(&format!("[[rules]]\n{text}"))[0]["apps"].as_array().unwrap() {
        let again = app_rules::member_value(app_rules::member_table(m));
        let same = &again == m
            || (m.is_table() && app_rules::member_table(m).len() == 1 && again.is_str()); // `{ exe = "b.exe" }`
        assert!(same, "{m:?} -> {again:?}");
    }
}

/// A key an app of a group does not have (a misplaced `action`, a typo such as `clas`): the
/// parse error points at the line but only says "data did not match any variant of untagged enum
/// AppMatch"; it does not name the key, as an unknown key of a rule is named.
#[test]
fn p15v6_bug_unknown_key_in_an_app_is_not_named() {
    let e = parse_str("[[rules]]
apps = [{ exe = \"a.exe\", action = \"tile\" }]
", "t").unwrap_err().to_string();
    assert!(e.contains("line 2"), "{e}");
    assert!(e.contains("action"), "the error should name the unknown key: {e}");
}

/// Membership: the executable ignoring case, a table app with extra conditions counts; a complex
/// app by its exact conditions.
#[test]
fn p15v6_ok_membership() {
    let r = rules_of(
        "[[rules]]\nexe = \"a.exe\"\nborder = false\n\
         [[rules]]\nexe = { regex = \"^s\" }\nborder = false\n\
         [[rules]]\nname = \"G\"\napps = [\"A.EXE\", { exe = { regex = \"^s\" } }]\n\
         [[rules]]\nname = \"H\"\napps = [{ exe = \"a.exe\", class = \"X\" }]\n",
    );
    let apps = app_rules::apps(&r);
    let a = apps.iter().find(|x| x.name.eq_ignore_ascii_case("a")).unwrap();
    assert_eq!(app_rules::groups_of(&r, a), [2, 3]);
    let s = apps.iter().find(|x| x.key == app_rules::AppKey::Rule(1)).unwrap();
    assert_eq!(app_rules::groups_of(&r, s), [2]);
    let g = apps.iter().find(|x| x.name == "G").unwrap();
    for q in ["a.exe", "^s", "g"] {
        assert!(app_rules::app_matches(&r, g, q), "{q}");
    }
}

/// A small deterministic generator (xorshift64*).
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn pick<'a>(&mut self, xs: &[&'a str]) -> &'a str {
        xs[self.below(xs.len() as u64) as usize]
    }
}

const PROFILES: [&str; 6] = [
    "action = \"tile\"\nworkspace = \"1\"\n",
    "action = \"ignore\"\n",
    "action = \"float\"\nborder = false\n",
    "workspace = \"2\"\n",
    "action = \"manage\"\n",
    "action = \"tile\"\n[[rules.windows]]\ntitle = \"Call\"\naction = \"float\"\n",
];

fn conditions(rng: &mut Rng) -> String {
    let mut s = match rng.below(10) {
        0 => "exe = { regex = \"^a\" }\n".to_owned(),
        1 => "class = \"Dlg\"\n".to_owned(),
        _ => format!("exe = \"{}\"\n", rng.pick(&["a.exe", "b.exe", "c.exe", "d.exe", "A.exe"])),
    };
    match rng.below(4) {
        0 if !s.starts_with("class") => s.push_str("class = \"Dlg\"\n"),
        1 => s.push_str("title = \"Call\"\n"),
        _ => {}
    }
    s
}

fn random_file(rng: &mut Rng) -> String {
    let n = 2 + rng.below(5);
    let mut text = String::new();
    for _ in 0..n {
        let profile = PROFILES[rng.below(PROFILES.len() as u64) as usize];
        if rng.below(8) == 0 {
            let a = rng.pick(&["a.exe", "b.exe", "c.exe", "e.exe"]);
            text.push_str(&format!("[[rules]]\napps = [\"{a}\", {{ class = \"Dlg\", exe = \"f.exe\" }}]\n{profile}"));
        } else {
            text.push_str(&format!("[[rules]]\n{}{profile}", conditions(rng)));
        }
    }
    text
}

fn grid() -> Vec<WindowInfo> {
    let mut out = Vec::new();
    for exe in ["a.exe", "b.exe", "c.exe", "d.exe", "e.exe", "f.exe", "ab.exe"] {
        for class in ["Dlg", "Main"] {
            for title in ["Call", "t"] {
                out.push(win(exe, class, title));
            }
        }
    }
    out
}

/// "Make a group" against the real engine: every group it makes behaves like the rules it
/// replaces, for every window of a grid, alone and above a community layer.
#[test]
fn p15v6_ok_make_group_random() {
    let base = parse(
        "[[rules]]\nexe = \"a.exe\"\naction = \"ignore\"\n[[rules]]\nexe = \"b.exe\"\nclass = \"Dlg\"\naction = \"ignore\"\n\
         [[rules]]\nexe = \"c.exe\"\naction = \"float\"\n",
    );
    let windows = grid();
    let mut rng = Rng(0x1234_5678_9abc_def1);
    let (mut made, mut refused) = (0, 0);
    for _ in 0..4000 {
        let text = random_file(&mut rng);
        let rules = rules_of(&text);
        for i in 0..rules.len() {
            let peers = app_rules::same_settings(&rules, i);
            if peers.is_empty() {
                continue;
            }
            let mut chosen = vec![i];
            chosen.extend(peers);
            let Ok(group) = app_rules::make_group(&rules, &chosen) else {
                refused += 1;
                continue;
            };
            made += 1;
            let after = app_rules::combined_rules(&rules, &chosen, group);
            let before = to_rules(&rules).unwrap();
            let after = to_rules(&after).unwrap();
            for layered in [false, true] {
                let b = if layered { base.clone() } else { Vec::new() };
                let x = RuleSet::compile_layered(&b, &before).unwrap();
                let y = RuleSet::compile_layered(&b, &after).unwrap();
                for w in &windows {
                    assert_eq!(outcome(x.evaluate(w)), outcome(y.evaluate(w)), "{w:?}\n{text}\nchosen {chosen:?}");
                }
            }
        }
    }
    eprintln!("make_group: made {made}, refused {refused}");
    assert!(made > 200 && refused > 200, "made {made}, refused {refused}");
}

/// "Make a group" checks the settings and the other rules, but not the limit of 64: rules that
/// compile one by one become a group that does not (5 apps × (1 + 13 variants) = 70 flat rules).
/// The file then has an error (saving is blocked until it is undone).
#[test]
fn p15v6_bug_make_group_ignores_the_cap() {
    let variants: String =
        (0..13).map(|k| format!("[[rules.windows]]\ntitle = \"t{k}\"\nborder = false\n")).collect::<Vec<_>>().join("");
    let text: String = ["a", "b", "c", "d", "e"]
        .iter()
        .map(|e| format!("[[rules]]\nexe = \"{e}.exe\"\naction = \"tile\"\n{variants}"))
        .collect();
    let rules = rules_of(&text);
    assert!(RuleSet::compile(&to_rules(&rules).unwrap()).is_ok(), "each rule compiles");
    let chosen = [0, 1, 2, 3, 4];
    let made = app_rules::make_group(&rules, &chosen);
    if let Ok(group) = made {
        let after = to_rules(&app_rules::combined_rules(&rules, &chosen, group)).unwrap();
        let compiled = RuleSet::compile(&after);
        assert!(compiled.is_ok(), "Make a group was offered, but the group does not compile: {compiled:?}");
    }
}
