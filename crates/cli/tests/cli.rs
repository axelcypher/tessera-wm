//! Integration tests of the `tesserac` binary: exit codes, output streams and the komorebi
//! migration. Every test runs the binary in a sandbox (configuration, data, machine directory and
//! home directory point into a temporary directory, the IPC endpoints into a namespace of their
//! own, so that a Tessera running on the machine is never reached).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

struct Sandbox {
    root: PathBuf,
    /// The IPC namespace of the runs ([`tessera_ipc::NAMESPACE_ENV`]); nothing serves it.
    namespace: String,
}

impl Sandbox {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("tesserac-it-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for dir in ["config", "data", "machine", "home", "runtime"] {
            std::fs::create_dir_all(root.join(dir)).unwrap();
        }
        let name: String = name.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
        Self { root, namespace: format!("tesserac-it-{}-{name}", std::process::id()) }
    }

    fn path(&self, rel: &str) -> PathBuf {
        self.root.join(rel)
    }

    fn write(&self, rel: &str, text: &str) -> PathBuf {
        let p = self.path(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, text).unwrap();
        p
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_tesserac"));
        cmd.args(args)
            .env("TESSERA_CONFIG_HOME", self.path("config"))
            .env("TESSERA_DATA_HOME", self.path("data"))
            .env("TESSERA_MACHINE_HOME", self.path("machine"))
            .env("HOME", self.path("home"))
            .env("USERPROFILE", self.path("home"))
            .env("KOMOREBI_CONFIG_HOME", self.path("home"))
            .env("WHKD_CONFIG_HOME", self.path("home/.config"))
            .env("XDG_RUNTIME_DIR", self.path("runtime"))
            .env(tessera_ipc::NAMESPACE_ENV, &self.namespace)
            .env_remove("TESSERA_LOG");
        cmd
    }

    fn run(&self, args: &[&str]) -> Run {
        Run(self.command(args).output().unwrap())
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

struct Run(Output);

impl Run {
    fn code(&self) -> i32 {
        self.0.status.code().unwrap_or(-1)
    }
    fn stdout(&self) -> String {
        String::from_utf8_lossy(&self.0.stdout).into_owned()
    }
    fn stderr(&self) -> String {
        String::from_utf8_lossy(&self.0.stderr).into_owned()
    }
    #[track_caller]
    fn expect(&self, code: i32) -> &Self {
        assert_eq!(self.code(), code, "stdout:\n{}\nstderr:\n{}", self.stdout(), self.stderr());
        self
    }
}

const KOMOREBI_JSON: &str = r#"{
  "default_workspace_padding": 12,
  "monitors": [ { "workspaces": [ { "name": "", "layout": "BSP" }, { "name": "web" } ] } ],
  "ignore_rules": [ { "kind": "Exe", "id": "Flow.Launcher.exe" } ]
}"#;

const WHKDRC: &str = ".shell pwsh\nalt + h : komorebic focus left\nalt + l : komorebic focus right\n";

#[test]
fn no_arguments_print_usage_and_exit_2() {
    let sb = Sandbox::new("noargs");
    let run = sb.run(&[]);
    run.expect(2);
    assert!(run.stderr().contains("Usage") || run.stdout().contains("Usage"));
    sb.run(&["--version"]).expect(0);
}

#[test]
fn unknown_commands_are_usage_errors() {
    // N13: exit code 2 and a hint at `tesserac commands`.
    let sb = Sandbox::new("unknown");
    let run = sb.run(&["fokus", "left"]);
    run.expect(2);
    assert!(run.stderr().contains("did you mean 'focus'"), "{}", run.stderr());
    assert!(run.stderr().contains("tesserac commands"), "{}", run.stderr());
    let run = sb.run(&["definitely-not-a-command"]);
    run.expect(2);
    assert!(run.stderr().contains("tesserac commands") && !run.stderr().contains("tesserac help"), "{}", run.stderr());
    sb.run(&["focus", "sideways"]).expect(2);
    sb.run(&["migrate", "--no-such-flag"]).expect(2);
}

#[test]
fn commands_need_a_running_daemon() {
    let sb = Sandbox::new("notrunning");
    // On Windows only requests that change nothing: the namespace keeps the runs away from a
    // Tessera of the user (`the_binary_reaches_only_the_daemon_of_its_namespace`), and a mistake
    // there must not move a window or stop it.
    let mut commands = vec![&["ping"][..], &["state"], &["visible-windows"]];
    if cfg!(unix) {
        commands.extend([&["focus", "left"][..], &["stop", "--whkd"]]);
    }
    for args in commands {
        let run = sb.run(args);
        run.expect(3);
        assert!(run.stderr().contains("is not running"), "{args:?}: {}", run.stderr());
        // P2v5-N1: the namespace is named, since a Tessera started without it is not reached.
        let namespace = format!("in the IPC namespace \"{}\" (TESSERA_IPC_NAMESPACE)", sb.namespace);
        assert!(run.stderr().contains(&namespace), "{args:?}: {}", run.stderr());
        assert!(!run.stderr().contains("tesserac start"), "{args:?}: {}", run.stderr());
    }
}

/// The binary takes its endpoints from [`tessera_ipc::NAMESPACE_ENV`]: it reaches a daemon served
/// in that namespace, and in the namespace of a sandbox nothing at all. Named pipes do not depend
/// on the sandbox directories, so the test process can serve one for the binary.
#[cfg(windows)]
#[test]
fn the_binary_reaches_only_the_daemon_of_its_namespace() {
    use std::time::{Duration, Instant};

    use tessera_ipc::{Client, PROTOCOL_VERSION, Reply, Request, Response, SERVICE_DAEMON};

    let namespace = tessera_ipc::isolate().unwrap();
    let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
    runtime.spawn(tessera_ipc::serve(
        SERVICE_DAEMON,
        |request: Request| async move {
            match request {
                Request::Ping => {
                    Reply::Response(Response::Pong { version: "0.0.0-isolated".into(), protocol: PROTOCOL_VERSION })
                }
                _ => Reply::Response(Response::error("a test daemon")),
            }
        },
        tokio::sync::broadcast::channel(4).0,
    ));
    let deadline = Instant::now() + Duration::from_secs(5);
    while Client::connect(SERVICE_DAEMON, Duration::from_millis(100)).is_err() {
        assert!(Instant::now() < deadline, "the test daemon did not start");
        std::thread::sleep(Duration::from_millis(20));
    }

    let sb = Sandbox::new("namespace");
    let run = Run(sb.command(&["ping"]).env(tessera_ipc::NAMESPACE_ENV, namespace).output().unwrap());
    run.expect(0);
    assert_eq!(run.stdout().trim(), "Tessera 0.0.0-isolated is running");
    let run = sb.run(&["ping"]);
    run.expect(3);
    assert!(run.stderr().contains("is not running"), "{}", run.stderr());
    runtime.shutdown_background();
}

#[test]
fn check_reports_valid_and_invalid_configurations() {
    let sb = Sandbox::new("check");
    let run = sb.run(&["check"]);
    run.expect(0);
    assert!(run.stdout().contains("configuration is valid"));
    sb.write("config/tessera.toml", "[hotkeys.bindings]\n\"alt+h\" = \"focuss left\"\n");
    let run = sb.run(&["check"]);
    run.expect(1);
    assert!(run.stderr().contains("did you mean 'focus'") && run.stderr().contains("line 2"), "{}", run.stderr());
}

#[test]
fn check_warns_about_stack_groups_that_do_nothing() {
    let sb = Sandbox::new("check-stack");
    sb.write(
        "config/tessera.toml",
        "[[rules]]\nexe = \"Discord.exe\"\nstack = \"chat\"\n\
         [[rules]]\nexe = \"calc.exe\"\nstack = \"chat\"\naction = \"float\"\n\
         [[rules]]\nexe = \"x.exe\"\nstack = \" \"\n",
    );
    let run = sb.run(&["check"]);
    run.expect(0);
    let out = run.stdout();
    assert!(out.contains("warning: rules[1].stack: floating windows are not stacked"), "{out}");
    assert!(out.contains("warning: rules[2].stack: the stack group name is empty"), "{out}");
    assert!(!out.contains("rules[0]"), "{out}");
    assert!(out.contains("configuration is valid (2 warnings)"), "{out}");
}

#[test]
fn init_does_not_overwrite_without_force() {
    let sb = Sandbox::new("init");
    sb.run(&["init"]).expect(0);
    assert!(sb.path("config/tessera.toml").is_file());
    sb.run(&["init"]).expect(1);
    sb.run(&["init", "--force"]).expect(0);
    sb.run(&["check"]).expect(0);
}

#[test]
fn migrate_dry_run_prints_only_toml() {
    // N2: `tesserac migrate --dry-run > tessera.toml` must produce a valid file.
    let sb = Sandbox::new("dryrun");
    let komorebi = sb.write("home/komorebi.json", KOMOREBI_JSON);
    let whkd = sb.write("home/.config/whkdrc", WHKDRC);
    let run =
        sb.run(&["migrate", "--dry-run", "--komorebi", komorebi.to_str().unwrap(), "--whkd", whkd.to_str().unwrap()]);
    run.expect(0);
    let stdout = run.stdout();
    assert!(stdout.starts_with("#:schema"), "{stdout}");
    assert!(!stdout.contains("migrated:") && !stdout.contains("# komorebi"), "status and report stay on stderr");
    let cfg = tessera_config::parse_str(&stdout, "stdout").unwrap();
    assert_eq!(cfg.layout.workspace_padding, 12);
    assert_eq!(cfg.hotkeys.bindings.len(), 2);
    assert!(run.stderr().contains("migrated:"), "{}", run.stderr());
    assert!(!run.stderr().contains("# komorebi → Tessera migration report"), "the report needs --report");
    assert!(!sb.path("config/tessera.toml").exists(), "a dry run writes nothing");
    let run = sb.run(&["migrate", "--dry-run", "--report", "--komorebi", komorebi.to_str().unwrap()]);
    run.expect(0);
    assert!(run.stderr().contains("# komorebi → Tessera migration report"), "{}", run.stderr());
    assert!(!run.stdout().contains("migration report"));
}

#[test]
fn migrate_writes_a_valid_configuration_and_report() {
    // N1: the reviewer's input (an empty workspace name) now yields a valid configuration.
    let sb = Sandbox::new("write");
    sb.write("home/komorebi.json", KOMOREBI_JSON);
    let run = sb.run(&["migrate"]);
    run.expect(0);
    assert!(run.stdout().is_empty(), "{}", run.stdout());
    assert!(run.stderr().contains("wrote"), "{}", run.stderr());
    assert!(sb.path("config/tessera.toml").is_file());
    let report = std::fs::read_to_string(sb.path("config/tessera.migration-report.md")).unwrap();
    assert!(report.contains("empty workspace name"), "{report}");
    sb.run(&["check"]).expect(0);
    // An existing configuration is not overwritten without --force.
    sb.run(&["migrate"]).expect(1);
    sb.run(&["migrate", "--force"]).expect(0);
}

#[test]
fn migrate_refuses_to_write_an_invalid_configuration() {
    // N1: validated together with the machine policy, exactly like `tesserac check`.
    let sb = Sandbox::new("invalid");
    sb.write("machine/policy.toml", "[hotkeys.modes.resize]\nenter = \"alt+h\"\n");
    let whkd = sb.write("home/.config/whkdrc", WHKDRC);
    let run = sb.run(&["migrate", "--whkd", whkd.to_str().unwrap()]);
    run.expect(1);
    assert!(run.stderr().contains("same key combination"), "{}", run.stderr());
    assert!(run.stderr().contains("not written"), "{}", run.stderr());
    assert!(!sb.path("config/tessera.toml").exists());
    let run = sb.run(&["migrate", "--force", "--whkd", whkd.to_str().unwrap()]);
    run.expect(1);
    assert!(sb.path("config/tessera.toml").exists(), "--force writes it anyway");
    sb.run(&["check"]).expect(1);
    // A dry run prints the result but still fails.
    let run = sb.run(&["migrate", "--dry-run", "--whkd", whkd.to_str().unwrap()]);
    run.expect(1);
    assert!(run.stdout().starts_with("#:schema"));
}

#[test]
fn migrate_resolves_files_relative_to_komorebi_json() {
    // N3: app_specific_configuration_path is resolved next to the given komorebi.json, and the
    // applications.json in the home directory is not used.
    let sb = Sandbox::new("relative");
    sb.write("home/applications.json", r#"{"HomeApp": {"ignore": [{"kind": "Exe", "id": "home.exe"}]}}"#);
    let komorebi =
        sb.write("other/komorebi.json", r#"{"app_specific_configuration_path": "apps/my-apps.json", "monitors": []}"#);
    sb.write("other/apps/my-apps.json", r#"{"OtherApp": {"floating": [{"kind": "Exe", "id": "other.exe"}]}}"#);
    let run = sb.run(&["migrate", "--dry-run", "--komorebi", komorebi.to_str().unwrap()]);
    run.expect(0);
    let out = run.stdout();
    assert!(out.contains("OtherApp") && !out.contains("HomeApp"), "{out}");
    assert!(run.stderr().contains("app_specific_configuration_path"), "{}", run.stderr());
    // Without the reference, applications.json next to komorebi.json is used.
    let komorebi = sb.write("third/komorebi.json", "{}");
    sb.write("third/applications.json", r#"{"ThirdApp": {"ignore": [{"kind": "Exe", "id": "third.exe"}]}}"#);
    let run = sb.run(&["migrate", "--dry-run", "--komorebi", komorebi.to_str().unwrap()]);
    run.expect(0);
    assert!(run.stdout().contains("ThirdApp") && !run.stdout().contains("HomeApp"), "{}", run.stdout());
    assert!(run.stderr().contains("next to komorebi.json"), "{}", run.stderr());
}

#[test]
fn migrate_warns_when_a_hotkey_file_yields_nothing() {
    // M5: an AutoHotkey file without recognizable bindings is not silently dropped.
    let sb = Sandbox::new("nohotkeys");
    let ahk = sb.write("home/komorebi.ahk", "!t::MsgBox(\"hello\")\n");
    let run = sb.run(&["migrate", "--dry-run", "--report", "--ahk", ahk.to_str().unwrap()]);
    run.expect(0);
    assert!(run.stderr().contains("produced no hotkey bindings"), "{}", run.stderr());
    assert!(run.stderr().contains("MsgBox"), "{}", run.stderr());
    let cfg = tessera_config::parse_str(&run.stdout(), "stdout").unwrap();
    assert!(!cfg.hotkeys.bindings.is_empty(), "Tessera's default bindings are used");
}

const YASB_CONFIG: &str = r#"
bars:
  main:
    dimensions: { height: 30 }
    widgets:
      left: ["ws"]
      right: ["clock", "github"]
widgets:
  ws:
    type: "komorebi.workspaces.WorkspaceWidget"
    options: { label_workspace_btn: "{name}", hide_empty_workspaces: true }
  clock:
    type: "yasb.clock.ClockWidget"
    options: { label: "<span></span> {%H:%M}" }
  github:
    type: "yasb.github.GithubWidget"
"#;

#[test]
fn migrate_converts_a_yasb_bar() {
    let sb = Sandbox::new("yasb");
    let config = sb.write("home/.config/yasb/config.yaml", YASB_CONFIG);
    sb.write(
        "home/.config/yasb/styles.css",
        ".yasb-bar { background-color: #1e1e2e; } .clock-widget .label { color: #89b4fa; }",
    );
    let run = sb.run(&["migrate", "--dry-run", "--report", "--yasb", config.to_str().unwrap()]);
    run.expect(0);
    let out = run.stdout();
    assert!(out.contains("Migrated from yasb"), "{out}");
    let cfg = tessera_config::parse_str(&out, "stdout").unwrap();
    assert_eq!(cfg.bar.left, ["ws"]);
    assert_eq!(cfg.bar.right, ["clock"]);
    assert_eq!(cfg.bar.height, 30);
    assert_eq!(cfg.bar.background, tessera_core::Color::rgb(0x1e, 0x1e, 0x2e));
    assert_eq!(cfg.bar.widgets["clock"].format.as_deref(), Some("\u{f017} %H:%M"));
    assert_eq!(cfg.bar.widgets["clock"].foreground, Some(tessera_core::Color::rgb(0x89, 0xb4, 0xfa)));
    assert_eq!(cfg.bar.widgets["ws"].hide_empty, Some(true));
    let err = run.stderr();
    assert!(err.contains("styles.css (next to config.yaml)"), "{err}");
    assert!(err.contains("yasb.github.GithubWidget"), "the report lists what was skipped: {err}");
    // --yasb-styles needs --yasb; a missing file is an error.
    sb.run(&["migrate", "--dry-run", "--yasb-styles", "x.css"]).expect(2);
    sb.run(&["migrate", "--dry-run", "--yasb", sb.path("home/none.yaml").to_str().unwrap()]).expect(1);
}

#[test]
fn migrate_reads_utf16_files() {
    let sb = Sandbox::new("utf16");
    let mut bytes = vec![0xFF, 0xFE];
    bytes.extend(KOMOREBI_JSON.encode_utf16().flat_map(u16::to_le_bytes));
    let path = sb.path("home/komorebi.json");
    std::fs::write(&path, bytes).unwrap();
    let run = sb.run(&["migrate", "--dry-run", "--komorebi", path.to_str().unwrap()]);
    run.expect(0);
    assert!(run.stdout().contains("workspace_padding = 12"), "{}", run.stdout());
}

#[test]
fn quickstart_and_schema_commands() {
    let sb = Sandbox::new("quickstart");
    let run = sb.run(&["quickstart"]);
    run.expect(0);
    assert!(sb.path("config/tessera.toml").is_file());
    assert!(run.stderr().contains("next steps"));
    sb.run(&["quickstart"]).expect(0);
    let schema = sb.run(&["schema"]);
    schema.expect(0);
    let komorebic = sb.run(&["static-config-schema"]);
    komorebic.expect(0);
    assert_eq!(schema.stdout(), komorebic.stdout());
    assert!(schema.stdout().contains("\"hotkeys\""));
}

#[test]
fn monitor_information_works_without_the_daemon() {
    let sb = Sandbox::new("monitors");
    sb.run(&["monitor-information"]).expect(0);
    let run = sb.run(&["monitor-information", "--json"]);
    run.expect(0);
    assert!(serde_json::from_str::<serde_json::Value>(&run.stdout()).unwrap().is_array());
}

#[test]
fn log_prints_the_end_of_the_newest_file() {
    let sb = Sandbox::new("log");
    sb.run(&["log", "-n", "5"]).expect(1);
    sb.write("data/logs/tessera.2026-10-14.log", "one\ntwo\nthree\n");
    let run = sb.run(&["log", "-n", "2"]);
    run.expect(0);
    assert_eq!(run.stdout(), "two\nthree\n");
    let run = sb.run(&["log"]);
    run.expect(0);
    assert!(run.stdout().contains("tessera.2026-10-14.log"));
}

#[test]
fn policy_location_is_not_user_controlled() {
    // H1: %ProgramData% (a per-user environment variable) does not move the machine policy.
    let sb = Sandbox::new("policy");
    let fake = sb.path("fake-programdata");
    let run =
        Run(sb.command(&["paths"]).env_remove("TESSERA_MACHINE_HOME").env("ProgramData", &fake).output().unwrap());
    run.expect(0);
    let policy = run.stdout().lines().find(|l| l.starts_with("policy:")).map(str::to_owned).unwrap_or_default();
    assert!(!policy.contains(&*fake.to_string_lossy()), "{policy}");
    assert!(Path::new(policy.trim_start_matches("policy:").trim()).ends_with("policy.toml"), "{policy}");
}

#[test]
fn machine_policy_is_applied_and_reported() {
    // The development override (debug builds only) points the machine directory into the
    // sandbox. The ownership check of machine files is covered by tessera-config's tests.
    let sb = Sandbox::new("policy-applied");
    sb.write("machine/policy.toml", "[general]\nresize_delta = 77\n");
    sb.write("config/tessera.toml", "[general]\nresize_delta = 10\n");
    let run = sb.run(&["check"]);
    run.expect(0);
    assert!(run.stdout().contains("locked by policy: general.resize_delta"), "{}", run.stdout());
    assert!(run.stdout().contains("overridden by the machine policy"), "{}", run.stdout());
}
