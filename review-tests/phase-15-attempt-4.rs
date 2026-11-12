// Review phase 15, attempt 4 (Nachprüfung): "Combine into one app" after the fix of P15v3-M1
// (refused when a member has `match = "any"` and the members share a `path`).
//
// Runs as an integration test of a scratch crate outside the workspace (no product file is
// touched), like `phase-15-attempt-3.rs`; the scratch crate shares the workspace's `Cargo.lock`
// and target directory:
//
//     [dependencies]
//     tessera-core = { path = "<repo>/crates/core" }
//     tessera-config = { path = "<repo>/crates/config" }
//     tessera-settings = { path = "<repo>/crates/settings" }
//     toml = { version = "1.1", features = ["preserve_order"] }
//     [[test]]
//     name = "phase15v4"
//     path = "<repo>/review-tests/phase-15-attempt-4.rs"
//
// `p15v4_ok_*`: behaviour the review confirms.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use tessera_config::parse_str;
use tessera_core::rules::{Rule, RuleOutcome, RuleSet};
use tessera_core::window::{WindowFlags, WindowInfo};
use toml::{Table, Value};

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

const PATH: &str = r"C:\x\x.exe";

fn cond(rng: &mut Rng, values: &[&str]) -> Value {
    match rng.below(3) {
        0 => Value::String(rng.pick(values).to_owned()),
        1 => {
            let mut t = Table::new();
            let n = 1 + rng.below(2);
            t.insert("any".into(), Value::Array((0..n).map(|_| Value::String(rng.pick(values).to_owned())).collect()));
            Value::Table(t)
        }
        _ => {
            let mut t = Table::new();
            t.insert("contains".into(), Value::String(rng.pick(&["l", "e", "a"]).to_owned()));
            Value::Table(t)
        }
    }
}

/// 2–4 flat entries for `x.exe`: all with the same path, or none (sometimes one other path),
/// random `class`/`title`, `match = "any"`, action and workspace.
fn random_entries(rng: &mut Rng) -> Vec<Value> {
    let n = 2 + rng.below(3);
    let with_path = rng.below(2) == 0;
    (0..n)
        .map(|i| {
            let mut t = Table::new();
            t.insert("exe".into(), Value::String("x.exe".into()));
            if with_path {
                let p = if rng.below(10) == 0 { r"D:\copy\x.exe" } else { PATH };
                t.insert("path".into(), Value::String(p.into()));
            }
            if rng.below(2) == 0 {
                t.insert("class".into(), cond(rng, &["Dlg", "Main"]));
            }
            if rng.below(2) == 0 {
                t.insert("title".into(), cond(rng, &["Prefs", "Tool"]));
            }
            if rng.below(3) == 0 {
                t.insert("match".into(), Value::String("any".into()));
            }
            if rng.below(4) != 0 {
                let a = rng.pick(&["tile", "float", "ignore", "manage"]);
                t.insert("action".into(), Value::String(a.into()));
            }
            if rng.below(2) == 0 {
                t.insert("workspace".into(), Value::String(format!("W{i}")));
            }
            Value::Table(t)
        })
        .collect()
}

fn compile(rules: &[Value]) -> RuleSet {
    let mut doc = Table::new();
    doc.insert("rules".into(), Value::Array(rules.to_vec()));
    let text = toml::to_string(&doc).unwrap();
    let parsed: Vec<Rule> = parse_str(&text, "test").unwrap_or_else(|e| panic!("{e}\n{text}")).rules.clone();
    RuleSet::compile(&parsed).unwrap()
}

/// What a window gets, without the indices of the matching rules. With `action = "ignore"` the
/// window is not managed (`classify` returns first), so nothing else is compared.
fn outcome(o: RuleOutcome) -> String {
    if o.action == Some(tessera_core::rules::RuleAction::Ignore) {
        return "ignored".into();
    }
    let o = RuleOutcome { matched: Vec::new(), ..o };
    format!("{o:?}")
}

/// Random entries of one app, combined where `combine` allows it: every window (exe, class,
/// title and path drawn from small sets) gets the same outcome before and after. Counts the
/// refusals of P15v3-M1 so that the run shows they occur.
#[test]
fn p15v4_ok_combine_keeps_the_outcome() {
    let mut rng = Rng(0x15_0004);
    let (mut combined, mut refused_any, mut compared) = (0, 0, 0);
    for _ in 0..2_500 {
        let rules = random_entries(&mut rng);
        let members: Vec<usize> = (0..rules.len()).collect();
        let c = match tessera_settings::app_rules::combine(&rules, &members) {
            Ok(c) => c,
            Err(e) => {
                if e.contains("matches any of its conditions") {
                    refused_any += 1;
                }
                continue;
            }
        };
        combined += 1;
        let before = compile(&rules);
        let after = compile(&[Value::Table(c.table.clone())]);
        for _ in 0..8 {
            let w = WindowInfo {
                exe: rng.pick(&["x.exe", "y.exe"]).to_owned(),
                class: rng.pick(&["Dlg", "Main", "Zed"]).to_owned(),
                title: rng.pick(&["Prefs", "Tool", "t"]).to_owned(),
                path: rng.pick(&[PATH, r"D:\copy\x.exe"]).to_owned(),
                flags: WindowFlags { visible: true, caption: true, resizable: true, ..WindowFlags::default() },
                ..WindowInfo::default()
            };
            compared += 1;
            assert_eq!(
                outcome(before.evaluate(&w)),
                outcome(after.evaluate(&w)),
                "combine changed the outcome for {w:?}\nbefore: {rules:?}\nafter: {:?}",
                c.table
            );
        }
    }
    eprintln!("combined {combined}, refused for match = any {refused_any}, windows compared {compared}");
    assert!(combined > 100 && refused_any > 10);
}

/// P15v3-M1 refuses also an entry with `match = "any"` and a path but without `class`/`title`,
/// although there the path is the only alternative and combining would keep the meaning.
#[test]
fn p15v4_ok_refusal_also_without_other_alternatives() {
    let text = "[[rules]]\nexe = \"x.exe\"\npath = 'C:\\x\\x.exe'\nmatch = \"any\"\naction = \"tile\"\n\
                [[rules]]\nexe = \"x.exe\"\npath = 'C:\\x\\x.exe'\nclass = \"Dlg\"\naction = \"float\"\n";
    let doc: Table = toml::from_str(text).unwrap();
    let rules = doc["rules"].as_array().unwrap().clone();
    let e = tessera_settings::app_rules::combine(&rules, &[0, 1]).unwrap_err();
    assert!(e.contains("matches any of its conditions"), "{e}");
}
