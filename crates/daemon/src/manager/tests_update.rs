use super::*;
use crate::updater::UpdateNotice;

fn update_status(m: &mut Manager<Desktop>) -> tessera_config::update::UpdateStatus {
    let Response::Json { value } = ipc(m, Request::UpdateStatus) else { panic!("expected json") };
    serde_json::from_value(value).unwrap()
}

#[test]
fn a_new_version_is_announced_in_the_tray() {
    let env = Env::new("update-tray");
    env.write_config(BASE_CONFIG);
    let mut m = env.manager(Desktop::with_monitors(1));
    m.start();
    let before = m.platform.notified.len();
    m.handle(Msg::Update(UpdateNotice { available: Some("9.9.9".into()), announce: true }));
    assert_eq!(m.platform.notified.len(), before + 1);
    assert_eq!(m.platform.notified.last().map(|(t, _)| t.as_str()), Some("Tessera 9.9.9 is available"));
    assert_eq!(m.platform.tray.update.as_deref(), Some("9.9.9"));
    assert!(m.platform.tray.tooltip.contains("Update 9.9.9 available"), "{}", m.platform.tray.tooltip);
    // Known already (after a restart): the menu entry only.
    m.handle(Msg::Update(UpdateNotice { available: Some("9.9.9".into()), announce: false }));
    assert_eq!(m.platform.notified.len(), before + 1);
    m.handle(Msg::Update(UpdateNotice { available: None, announce: false }));
    assert_eq!(m.platform.tray.update, None);
}

#[test]
fn the_status_is_answered_without_an_update_thread() {
    let env = Env::new("update-status");
    env.write_config(&format!("{BASE_CONFIG}[update]\nchannel = \"prerelease\"\ninterval_hours = 12\n"));
    let mut m = env.manager(Desktop::with_monitors(1));
    m.start();
    let s = update_status(&mut m);
    assert_eq!(s.current, env!("CARGO_PKG_VERSION"));
    assert_eq!(s.build, tessera_common::build_number());
    assert!(s.enabled && !s.locked);
    assert_eq!((s.channel, s.interval_hours), (tessera_config::update::UpdateChannel::Prerelease, 12));
    let Response::Error { message } = ipc(&mut m, Request::CheckForUpdate) else { panic!("expected an error") };
    assert!(message.contains("not running"), "{message}");
    let Response::Error { message } = ipc(&mut m, Request::InstallUpdate { version: "9.9.9".into() }) else {
        panic!("expected an error")
    };
    assert!(message.contains("not running"), "{message}");
}

/// An elevated Tessera does not install updates for processes that are not elevated.
#[test]
fn an_elevated_tessera_refuses_installations_from_unelevated_clients() {
    let env = Env::new("update-elevated");
    env.write_config(BASE_CONFIG);
    let mut d = Desktop::with_monitors(1);
    d.elevated = true;
    let mut m = env.manager(d);
    m.start();
    let medium =
        tessera_ipc::Peer { pid: Some(42), elevated: Some(false), integrity: Some(tessera_ipc::Integrity::Medium) };
    for peer in [medium, tessera_ipc::Peer::unknown()] {
        let Response::Error { message } = ipc_from(&mut m, Request::InstallUpdate { version: "9.9.9".into() }, peer)
        else {
            panic!("expected an error")
        };
        assert!(message.contains("refused"), "{message}");
    }
    let high = tessera_ipc::Peer { pid: Some(43), elevated: Some(true), integrity: Some(tessera_ipc::Integrity::High) };
    let Response::Error { message } = ipc_from(&mut m, Request::InstallUpdate { version: "9.9.9".into() }, high) else {
        panic!("expected an error")
    };
    assert!(message.contains("not running"), "authorized, then refused for another reason: {message}");
}

/// A machine policy that switches the updates off refuses checks and installations and hides
/// what was found.
#[test]
fn the_machine_policy_can_switch_updates_off() {
    let env = Env::new("update-policy");
    env.write_config(BASE_CONFIG);
    std::fs::write(env.dir.join("policy.toml"), "[update]\nenabled = false\n").unwrap();
    let sources = tessera_config::Sources {
        machine_defaults: None,
        user: env.dir.join("tessera.toml"),
        policy: Some(env.dir.join("policy.toml")),
    };
    let loaded = tessera_config::load_from_with(&sources, &tessera_config::LoadOptions::unverified()).unwrap();
    let (tx, _) = broadcast::channel(16);
    let mut m = Manager::new(Desktop::with_monitors(1), loaded, env.options(), tx, None).unwrap();
    m.start();
    let s = update_status(&mut m);
    assert!(!s.enabled && s.locked);
    let before = m.platform.notified.len();
    m.handle(Msg::Update(UpdateNotice { available: Some("9.9.9".into()), announce: true }));
    assert_eq!(m.platform.notified.len(), before);
    assert_eq!(m.platform.tray.update, None);
    for request in [Request::CheckForUpdate, Request::InstallUpdate { version: "9.9.9".into() }] {
        let Response::Error { message } = ipc(&mut m, request) else { panic!("expected an error") };
        assert!(message.contains("disabled by the machine policy"), "{message}");
    }
}
