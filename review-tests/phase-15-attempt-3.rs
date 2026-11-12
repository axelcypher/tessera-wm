// Review phase 15, attempt 3 (Nachtrag): OR conditions (`{ any = [...] }`, `match = "any"`),
// `path` in window variants, the expansion into flat rules (at most 64), `tesserac check`, and
// "Combine into one app" with the new `match` key.
//
// Runs as an integration test of a scratch crate outside the workspace (no product file is
// touched), like `phase-15-attempt-2.rs`; the scratch crate shares the workspace's `Cargo.lock`
// and target directory:
//
//     [dependencies]
//     tessera-core = { path = "<repo>/crates/core" }
//     tessera-config = { path = "<repo>/crates/config" }
//     tessera-settings = { path = "<repo>/crates/settings" }
//     toml = "0.9"
//     [[test]]
//     name = "phase15v3"
//     path = "<repo>/review-tests/phase-15-attempt-3.rs"
//
// `p15v3_ok_*`: behaviour the review confirms. `p15v3_bug_*`: findings (fail on purpose).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Instant;

use tessera_config::{Severity, parse_str, validate};
use tessera_core::rules::{
    AnyOf, ConditionsMatch, MAX_ALTERNATIVES, Matcher, Pattern, Rule, RuleAction, RuleSet, WindowVariant, WindowsMatch,
    WorkspaceRef,
};
use tessera_core::window::{WindowFlags, WindowInfo};
use toml::{Table, Value};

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
    fn pick<'a>(&mut self, xs: &'a [&'a str]) -> &'a str {
        xs[usize::try_from(self.below(xs.len() as u64)).unwrap()]
    }
}

const VALUES: [&str; 3] = ["a", "b", "ab"];

/// A random condition tree without empty lists: equals, contains (maybe negated), lists that
/// must all match and `any` lists.
fn matcher(rng: &mut Rng, depth: u32) -> Matcher {
    let leaf = depth == 0 || rng.below(3) == 0;
    if leaf {
        return if rng.below(2) == 0 {
            Matcher::Equals(rng.pick(&VALUES).to_owned())
        } else {
            Matcher::Pattern(Pattern {
                contains: Some(rng.pick(&["a", "b"]).to_owned()),
                negate: rng.below(4) == 0,
                ..Pattern::default()
            })
        };
    }
    let n = 1 + rng.below(3);
    let list: Vec<Matcher> = (0..n).map(|_| matcher(rng, depth - 1)).collect();
    if rng.below(2) == 0 { Matcher::All(list) } else { Matcher::Any(AnyOf { any: list }) }
}

/// The reference semantics of a condition tree (case-insensitive).
fn holds(m: &Matcher, value: &str) -> bool {
    let v = value.to_lowercase();
    match m {
        Matcher::Equals(s) => v == s.to_lowercase(),
        Matcher::Pattern(p) => {
            let hit = p.contains.as_ref().is_some_and(|c| v.contains(&c.to_lowercase()));
            hit != p.negate
        }
        Matcher::All(list) => list.iter().all(|m| holds(m, value)),
        Matcher::Any(AnyOf { any }) => any.iter().any(|m| holds(m, value)),
    }
}

/// The number of flat alternatives of a condition (its disjunctive normal form).
fn count(m: &Matcher) -> u128 {
    match m {
        Matcher::Equals(_) | Matcher::Pattern(_) => 1,
        Matcher::All(list) => list.iter().map(count).product(),
        Matcher::Any(AnyOf { any }) if any.is_empty() => 1,
        Matcher::Any(AnyOf { any }) => any.iter().map(count).sum(),
    }
}

/// Reference: conditions on class/title/path combined with `mode` (`None` adds nothing).
fn group_holds(fields: [Option<&Matcher>; 3], mode: ConditionsMatch, w: &WindowInfo) -> bool {
    let values = [&w.class, &w.title, &w.path];
    let set: Vec<bool> = fields.iter().zip(values).filter_map(|(m, v)| m.map(|m| holds(m, v))).collect();
    match mode {
        ConditionsMatch::All => set.iter().all(|b| *b),
        ConditionsMatch::Any => set.is_empty() || set.iter().any(|b| *b),
    }
}

/// Reference: number of flat alternatives of a group.
fn group_count(fields: [Option<&Matcher>; 3], mode: ConditionsMatch) -> u128 {
    let counts: Vec<u128> = fields.iter().flatten().map(|m| count(m)).collect();
    match mode {
        ConditionsMatch::All => counts.iter().product(),
        ConditionsMatch::Any if counts.is_empty() => 1,
        ConditionsMatch::Any => counts.iter().sum(),
    }
}

fn opt(rng: &mut Rng, depth: u32) -> Option<Matcher> {
    (rng.below(2) == 0).then(|| matcher(rng, depth))
}

fn mode(rng: &mut Rng) -> ConditionsMatch {
    if rng.below(2) == 0 { ConditionsMatch::All } else { ConditionsMatch::Any }
}

fn window(rng: &mut Rng) -> WindowInfo {
    WindowInfo {
        exe: rng.pick(&["app.exe", "other.exe"]).to_owned(),
        class: rng.pick(&VALUES).to_owned(),
        title: rng.pick(&VALUES).to_owned(),
        path: rng.pick(&VALUES).to_owned(),
        flags: WindowFlags { visible: true, caption: true, resizable: true, ..WindowFlags::default() },
        ..WindowInfo::default()
    }
}

/// A random rule for `app.exe` with up to two variants, each setting its own workspace.
fn random_rule(rng: &mut Rng, depth: u32) -> Rule {
    let variants = rng.below(3);
    let windows = (0..variants)
        .map(|j| {
            let mut v = WindowVariant {
                class: opt(rng, depth),
                title: opt(rng, depth),
                path: opt(rng, depth),
                conditions: mode(rng),
                workspace: Some(WorkspaceRef::Name(format!("V{j}"))),
                ..WindowVariant::default()
            };
            if v.class.is_none() && v.title.is_none() && v.path.is_none() {
                v.title = Some(matcher(rng, depth));
            }
            v
        })
        .collect();
    Rule {
        exe: Some(Matcher::Equals("app.exe".into())),
        class: opt(rng, depth),
        title: opt(rng, depth),
        path: opt(rng, depth),
        conditions: mode(rng),
        workspace: Some(WorkspaceRef::Name("R".into())),
        windows_match: if rng.below(2) == 0 { WindowsMatch::All } else { WindowsMatch::First },
        windows,
        ..Rule::default()
    }
}

fn rule_fields(r: &Rule) -> [Option<&Matcher>; 3] {
    [r.class.as_ref(), r.title.as_ref(), r.path.as_ref()]
}

fn variant_fields(v: &WindowVariant) -> [Option<&Matcher>; 3] {
    [v.class.as_ref(), v.title.as_ref(), v.path.as_ref()]
}

/// The expansion is the disjunctive normal form: for random rules and windows, the rule applies
/// exactly when exe AND (class/title/path under `match`) holds, a variant exactly when the rule's
/// conditions AND the variant's hold; with "first" only the first such variant applies. The
/// number of flat rules is the exact DNF count, and above 64 the rule is refused.
#[test]
fn p15v3_ok_expansion_is_the_dnf() {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let (mut compiled, mut refused) = (0, 0);
    for _ in 0..2_000 {
        let rule = random_rule(&mut rng, 3);
        let own = group_count(rule_fields(&rule), rule.conditions);
        let total = own + own * rule.windows.iter().map(|v| group_count(variant_fields(v), v.conditions)).sum::<u128>();
        let result = RuleSet::compile(std::slice::from_ref(&rule));
        if total > MAX_ALTERNATIVES as u128 {
            assert!(result.is_err(), "{total} alternatives accepted: {rule:?}");
            refused += 1;
            continue;
        }
        let rs = result.unwrap_or_else(|e| panic!("{e}: {rule:?}"));
        assert_eq!(rs.len() as u128, total, "{rule:?}");
        compiled += 1;
        for _ in 0..8 {
            let w = window(&mut rng);
            let exe = w.exe == "app.exe";
            let base = exe && group_holds(rule_fields(&rule), rule.conditions, &w);
            let variants: Vec<bool> =
                rule.windows.iter().map(|v| base && group_holds(variant_fields(v), v.conditions, &w)).collect();
            let o = rs.evaluate(&w);
            let from = |want: Option<usize>| o.matched.iter().any(|&i| rs.origin(i).is_some_and(|(_, g)| g.window == want));
            assert_eq!(from(None), base, "rule: {rule:?} {w:?}");
            let expected_ws = if rule.windows_match == WindowsMatch::First {
                variants.iter().position(|b| *b).map(|j| format!("V{j}"))
            } else {
                variants.iter().rposition(|b| *b).map(|j| format!("V{j}"))
            }
            .or_else(|| base.then(|| "R".to_owned()));
            assert_eq!(o.workspace, expected_ws.map(WorkspaceRef::Name), "{rule:?} {w:?}");
            if rule.windows_match == WindowsMatch::First {
                // Only flat rules of one variant apply.
                let applied: std::collections::BTreeSet<usize> =
                    o.matched.iter().filter_map(|&i| rs.origin(i).and_then(|(_, g)| g.window)).collect();
                assert!(applied.len() <= 1, "{applied:?}");
            }
        }
    }
    assert!(compiled > 500 && refused > 20, "{compiled} compiled, {refused} refused");
}

/// Pathological nesting (lists of `any` lists, deep and wide) is refused without building the
/// combinations: every case answers at once.
#[test]
fn p15v3_ok_no_blow_up_before_the_cap() {
    let wide = |n: usize| Matcher::Any(AnyOf { any: (0..n).map(|i| Matcher::Equals(format!("t{i}"))).collect() });
    // 40 lists of 40 alternatives: 40^40 combinations.
    let product = Matcher::All((0..40).map(|_| wide(40)).collect());
    // 60 levels of (any [all [<deeper>, any [a, b]], any [a, b]]): a tree of linear size whose
    // alternatives grow exponentially (c -> 2c + 2).
    let mut deep = wide(2);
    for _ in 0..60 {
        deep = Matcher::Any(AnyOf { any: vec![Matcher::All(vec![deep, wide(2)]), wide(2)] });
    }
    let started = Instant::now();
    for m in [product, deep] {
        let rule = Rule {
            exe: Some(Matcher::Equals("a.exe".into())),
            class: Some(m.clone()),
            title: Some(m.clone()),
            conditions: ConditionsMatch::Any,
            windows: vec![WindowVariant { path: Some(m), ..WindowVariant::default() }],
            ..Rule::default()
        };
        assert!(rule.expand().is_err());
        assert!(RuleSet::compile(&[rule]).is_err());
    }
    assert!(started.elapsed().as_millis() < 2_000, "{:?}", started.elapsed());
}

/// In-rule action override with duplicated flat rules: a variant with `match = "any"` that
/// matches by both alternatives replaces the rule's `ignore`; `manage` from either alternative
/// forces management; the rule's own alternatives do not let an `ignore` win over a variant.
#[test]
fn p15v3_ok_actions_with_duplicates() {
    let rules = parse(
        "[[rules]]\nexe = \"app.exe\"\nmatch = \"any\"\nclass = \"K\"\ntitle = \"T\"\naction = \"ignore\"\n\
         [[rules.windows]]\nmatch = \"any\"\nclass = \"K\"\ntitle = { any = [\"T\", \"U\"] }\naction = \"manage\"\n",
    );
    let rs = RuleSet::compile(&rules).unwrap();
    // 2 own alternatives, 2 × 3 for the variant.
    assert_eq!(rs.len(), 8);
    let w = |class: &str, title: &str| WindowInfo {
        exe: "app.exe".into(),
        class: class.into(),
        title: title.into(),
        flags: WindowFlags { visible: true, ..WindowFlags::default() },
        ..WindowInfo::default()
    };
    let o = rs.evaluate(&w("K", "T"));
    assert_eq!((o.action, o.forced), (Some(RuleAction::Manage), true), "{o:?}");
    let o = rs.evaluate(&w("X", "U"));
    assert_eq!(o.action, None, "the rule's conditions are not met");
    let o = rs.evaluate(&w("X", "T"));
    assert_eq!((o.action, o.forced), (Some(RuleAction::Manage), true), "{o:?}");
}

fn parse(text: &str) -> Vec<Rule> {
    parse_str(text, "test").unwrap().rules.clone()
}

fn diags(text: &str, sev: Severity) -> Vec<String> {
    let cfg = parse_str(text, "test").unwrap();
    validate(&cfg).into_iter().filter(|d| d.severity == sev).map(|d| d.to_string()).collect()
}

/// `tesserac check`: a rule over the cap is one error naming the rule; an error in a variant's
/// alternatives names the variant once; an empty `any` is reported.
#[test]
fn p15v3_ok_check_names_the_rule() {
    let e = diags(
        "[[rules]]\nexe = \"a.exe\"\nmatch = \"any\"\nclass = { any = [\"1\",\"2\",\"3\",\"4\",\"5\",\"6\",\"7\",\"8\"] }\n\
         [[rules.windows]]\ntitle = { any = [\"1\",\"2\",\"3\",\"4\",\"5\",\"6\",\"7\",\"8\"] }\n",
        Severity::Error,
    );
    // 8 own + 8 × 8 = 72 > 64.
    assert!(e.len() == 1 && e[0].contains("rules[0]") && e[0].contains("too many alternatives"), "{e:?}");
    let e = diags("[[rules]]\nexe = \"a.exe\"\ntitle = { any = [] }\n", Severity::Error);
    assert_eq!(e.len(), 1, "{e:?}");
}

/// "Combine into one app" with a member that sets `match = "any"` and a `path`: the member
/// matched `exe AND (class OR title OR path)`; combined, the path moves to the app and becomes
/// required (`exe AND path AND (class OR title)`). Combining should refuse or keep the meaning.
#[test]
fn p15v3_bug_combine_moves_the_path_out_of_an_any_group() {
    let text = "[[rules]]\nexe = \"x.exe\"\npath = 'C:\\x\\x.exe'\naction = \"tile\"\n\
                [[rules]]\nexe = \"x.exe\"\npath = 'C:\\x\\x.exe'\nmatch = \"any\"\nclass = \"Dlg\"\ntitle = \"Prefs\"\naction = \"float\"\n";
    let doc: Table = toml::from_str(text).unwrap();
    let rules = doc["rules"].as_array().unwrap().clone();
    let Ok(c) = tessera_settings::app_rules::combine(&rules, &[0, 1]) else { return };
    let before = parse(text);
    let mut after_doc = Table::new();
    after_doc.insert("rules".into(), Value::Array(vec![Value::Table(c.table)]));
    let after = parse(&toml::to_string(&after_doc).unwrap());
    let (before, after) = (RuleSet::compile(&before).unwrap(), RuleSet::compile(&after).unwrap());
    // A window of another copy of x.exe with the class: before, the second entry floats it
    // (its class is enough); after, the variant needs the app's path as well.
    let w = WindowInfo {
        exe: "x.exe".into(),
        class: "Dlg".into(),
        title: "t".into(),
        path: r"D:\copy\x.exe".into(),
        flags: WindowFlags { visible: true, ..WindowFlags::default() },
        ..WindowInfo::default()
    };
    assert_eq!(before.evaluate(&w).action, after.evaluate(&w).action, "combine changed the outcome");
}
