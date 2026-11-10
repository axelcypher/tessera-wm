// Tests of the review of phase 14, attempt 3 (follow-up of c5f464e).
//
// Run them by appending `include!("../../../../review-tests/phase-14-attempt-3.rs");` to
// `crates/daemon/src/updater/tests.rs` (they use its fake `Env` and `write_installer`).
// `p14v3_bug_*` documents a finding and fails until it is fixed.

/// P14v3-N1: `WinUpdateSystem::folders` checks only that `ProgramData\Tessera` is a real folder,
/// not its subfolder `updates`. If `updates` already exists as a junction (e.g. put there by a
/// user before the MSI made the folder admin-only: the MSI resets the folder's owner and DACL,
/// but keeps entries inside it), `write_installer` follows it: it deletes `Tessera-*.msi` in the
/// junction's target and writes the installer there.
#[cfg(windows)]
#[test]
fn p14v3_bug_a_junction_below_the_machine_folder_is_followed() {
    let env = Env::new("p14v3-junction");
    let machine = env.dir.join("machine");
    let target = env.dir.join("elsewhere");
    std::fs::create_dir_all(&machine).unwrap();
    std::fs::create_dir_all(&target).unwrap();
    std::fs::write(target.join("Tessera-keep.msi"), b"foreign").unwrap();
    let updates = machine.join("updates");
    let made = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(&updates)
        .arg(&target)
        .output()
        .is_ok_and(|o| o.status.success());
    if !made {
        eprintln!("mklink /J not available; skipped");
        return;
    }
    // The only check `folders` makes passes for the machine folder ...
    let real = std::fs::symlink_metadata(&machine).is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink());
    assert!(real);
    // ... and the write goes through the junction below it.
    let result = write_installer(&updates, "Tessera-0.2.1-windows-x64.msi", b"msi", false);
    let followed = target.join("Tessera-0.2.1-windows-x64.msi").exists();
    let deleted = !target.join("Tessera-keep.msi").exists();
    let _ = std::fs::remove_dir(&updates);
    assert!(
        result.is_err() || !(followed || deleted),
        "written through the junction: {result:?}, msi in target: {followed}, foreign file deleted: {deleted}"
    );
}
