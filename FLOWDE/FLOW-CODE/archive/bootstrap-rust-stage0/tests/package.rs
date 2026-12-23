use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use flowcode::artifact::ABI_VERSION;
use flowcode::package::{
    PackageError, UpgradeRelation, check_upgrade_compat, decode_and_verify_package, encode_package,
    pack_project, scaffold_project,
};

fn unique_temp_dir(label: &str) -> PathBuf {
    static COUNTER: AtomicUsize = AtomicUsize::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("flowcode_pkg_{label}_{nanos}_{seq}"));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn package_pack_is_deterministic_and_verifies_integrity_and_abi() {
    let dir = unique_temp_dir("det");
    let proj = dir.join("demo_cli");
    scaffold_project("cli", &proj, "demo_cli").expect("scaffold cli");

    let pkg1 = pack_project(
        &proj.join("main.flow"),
        Some("demo_cli"),
        Some("1.0.0"),
        false,
    )
    .expect("pack 1");
    let pkg2 = pack_project(
        &proj.join("main.flow"),
        Some("demo_cli"),
        Some("1.0.0"),
        false,
    )
    .expect("pack 2");
    let bytes1 = encode_package(&pkg1).expect("encode 1");
    let bytes2 = encode_package(&pkg2).expect("encode 2");
    assert_eq!(bytes1, bytes2, "package bytes must be deterministic");

    let decoded = decode_and_verify_package(&bytes1, ABI_VERSION).expect("verify ok");
    assert_eq!(decoded.name, "demo_cli");
    assert_eq!(decoded.version, "1.0.0");

    // ABI mismatch rejected explicitly
    let err = decode_and_verify_package(&bytes1, ABI_VERSION + 1).expect_err("abi mismatch");
    assert!(matches!(
        err,
        PackageError::AbiMismatch {
            expected: 2,
            found: 1
        }
    ));

    // Single-bit tamper detected via checksum
    let mut tampered = bytes1.clone();
    tampered[20] ^= 0x01;
    let err = decode_and_verify_package(&tampered, ABI_VERSION).expect_err("checksum mismatch");
    assert_eq!(err, PackageError::ChecksumMismatch);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn package_upgrade_downgrade_and_capability_escalation_report() {
    let dir = unique_temp_dir("upgrade");
    let v1_path = dir.join("v1.flow");
    let v2_path = dir.join("v2.flow");
    fs::write(&v1_path, "use io\n\n@main\n    \"hello\" -> io.show\n").expect("write v1");
    fs::write(
        &v2_path,
        "use io\nuse fs\n\n@main\n    fs.exists \"a\" | false -> io.show\n",
    )
    .expect("write v2");

    let v1 = pack_project(&v1_path, Some("svc"), Some("1.0.0"), false).expect("pack v1");
    let v2 = pack_project(&v2_path, Some("svc"), Some("1.1.0"), false).expect("pack v2");

    let up = check_upgrade_compat(&v1, &v2).expect("upgrade report");
    assert_eq!(up.relation, UpgradeRelation::Upgrade);
    assert!(!up.abi_changed);
    assert_eq!(up.newly_requested_capabilities, vec!["filesystem"]);

    let down = check_upgrade_compat(&v2, &v1).expect("downgrade report");
    assert_eq!(down.relation, UpgradeRelation::Downgrade);
    assert!(down.newly_requested_capabilities.is_empty());

    let same = check_upgrade_compat(&v1, &v1).expect("same report");
    assert_eq!(same.relation, UpgradeRelation::SameVersion);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn cli_new_pkg_and_test_end_to_end_for_cli_and_app_templates() {
    let bin = env!("CARGO_BIN_EXE_flowcode");
    let dir = unique_temp_dir("cli_e2e");

    let app_dir = dir.join("my_app");
    let status = Command::new(bin)
        .args(["new", "app"])
        .arg(&app_dir)
        .status()
        .expect("flow new app");
    assert!(status.success());

    let check_app = Command::new(bin)
        .args(["app", "check"])
        .arg(app_dir.join("flowapp.toml"))
        .status()
        .expect("flow app check");
    assert!(check_app.success());

    let test_app = Command::new(bin)
        .args(["test"])
        .arg(&app_dir)
        .status()
        .expect("flow test app");
    assert!(test_app.success());

    let bundle = dir.join("my_app.flowpkg");
    let pack = Command::new(bin)
        .args(["pkg", "pack"])
        .arg(app_dir.join("flowapp.toml"))
        .arg("-o")
        .arg(&bundle)
        .arg("--release")
        .status()
        .expect("flow pkg pack");
    assert!(pack.success());

    let verify = Command::new(bin)
        .args(["pkg", "verify"])
        .arg(&bundle)
        .status()
        .expect("flow pkg verify");
    assert!(verify.success());

    let info = Command::new(bin)
        .args(["pkg", "info"])
        .arg(&bundle)
        .output()
        .expect("flow pkg info");
    assert!(info.status.success());
    let stdout = String::from_utf8_lossy(&info.stdout);
    assert!(stdout.contains("package: my_app 0.1.0"));
    assert!(stdout.contains("ui/app.slint"));
    assert!(stdout.contains("app.flowc"));

    let _ = fs::remove_dir_all(&dir);
}
