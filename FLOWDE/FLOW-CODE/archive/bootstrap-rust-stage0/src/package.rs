//! Deterministic FlowCode application package format (`.flowpkg`), integrity verification,
//! ABI/version compatibility checks, and project scaffolding (`flow new`).
//!
//! Wire format (`FLPK`, little-endian, zero timestamps, zero absolute build paths):
//! - `0..4`: magic `"FLPK"`
//! - `4..6`: `PKG_FORMAT_VERSION` (`u16`, currently `1`)
//! - `6..8`: `ABI_VERSION` (`u16`, matches `artifact::ABI_VERSION`)
//! - `8..10`: `artifact_format_version` (`u16`, `1` or `2`)
//! - `10..14`: `capabilities` (`u32`, bitmask `0..=6`)
//! - `name`: length-prefixed UTF-8 string
//! - `version`: length-prefixed UTF-8 semver (`major.minor.patch`)
//! - `target`: length-prefixed UTF-8 target string (e.g. `"portable-bytecode"` or `"linux-x86_64"`)
//! - `entry`: length-prefixed UTF-8 relative path inside package
//! - `files`: `u32 count`, sorted strictly ascending by relative path; each entry stores
//!   `(path: str, file_checksum: u64, bytes: u32 len + raw bytes)`
//! - `end-8..end`: FNV-1a 64-bit checksum over bytes `0..end-8` (detects accidental corruption
//!   or casual modification; not a cryptographic signature).

use std::collections::BTreeSet;
use std::fmt;
use std::fs;
use std::path::{Component, Path};

use crate::artifact::{self, ABI_VERSION};
use crate::compiler::{self, Backend};
use crate::embed::AppManifest;

pub const PACKAGE_MAGIC: &[u8; 4] = b"FLPK";
pub const PKG_FORMAT_VERSION: u16 = 1;

const FNV_OFFSET_BASIS: u64 = 0xcbf29ce484222325;
const FNV_PRIME: u64 = 0x0100000001b3;

fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash = FNV_OFFSET_BASIS;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    hash
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageFile {
    pub path: String,
    pub checksum: u64,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlowPackage {
    pub pkg_format_version: u16,
    pub abi_version: u16,
    pub artifact_format_version: u16,
    pub capabilities: u32,
    pub name: String,
    pub version: String,
    pub target: String,
    pub entry: String,
    pub files: Vec<PackageFile>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PackageError {
    InvalidFormat(String),
    ChecksumMismatch,
    AbiMismatch { expected: u16, found: u16 },
    FileChecksumMismatch { path: String },
    Io(String),
    Build(String),
}

impl fmt::Display for PackageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidFormat(msg) => write!(f, "invalid package: {msg}"),
            Self::ChecksumMismatch => {
                write!(f, "package checksum mismatch (corrupted or modified)")
            }
            Self::AbiMismatch { expected, found } => write!(
                f,
                "package ABI mismatch: host expects ABI v{expected}, package targets ABI v{found}"
            ),
            Self::FileChecksumMismatch { path } => {
                write!(f, "checksum mismatch for package file {path:?}")
            }
            Self::Io(msg) => write!(f, "package I/O error: {msg}"),
            Self::Build(msg) => write!(f, "package build error: {msg}"),
        }
    }
}

impl std::error::Error for PackageError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpgradeRelation {
    Upgrade,
    SameVersion,
    Downgrade,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpgradeReport {
    pub relation: UpgradeRelation,
    pub abi_changed: bool,
    pub newly_requested_capabilities: Vec<&'static str>,
}

fn parse_semver(version: &str) -> Result<(u64, u64, u64), PackageError> {
    let parts: Vec<&str> = version.split('.').collect();
    if parts.len() != 3 {
        return Err(PackageError::InvalidFormat(format!(
            "version {version:?} must follow MAJOR.MINOR.PATCH"
        )));
    }
    let major = parts[0].parse::<u64>().map_err(|_| {
        PackageError::InvalidFormat(format!("invalid major version in {version:?}"))
    })?;
    let minor = parts[1].parse::<u64>().map_err(|_| {
        PackageError::InvalidFormat(format!("invalid minor version in {version:?}"))
    })?;
    let patch = parts[2].parse::<u64>().map_err(|_| {
        PackageError::InvalidFormat(format!("invalid patch version in {version:?}"))
    })?;
    Ok((major, minor, patch))
}

fn is_safe_relative_path(raw: &str) -> bool {
    if raw.is_empty() || raw.contains('\0') || raw.contains('\\') {
        return false;
    }
    let path = Path::new(raw);
    if path.is_absolute() {
        return false;
    }
    path.components().all(|c| matches!(c, Component::Normal(_)))
}

fn write_str(out: &mut Vec<u8>, s: &str) {
    let bytes = s.as_bytes();
    out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(bytes);
}

fn read_u16(bytes: &[u8], cursor: &mut usize) -> Result<u16, PackageError> {
    let slice = bytes
        .get(*cursor..*cursor + 2)
        .ok_or_else(|| PackageError::InvalidFormat("unexpected end of package".to_owned()))?;
    *cursor += 2;
    Ok(u16::from_le_bytes([slice[0], slice[1]]))
}

fn read_u32(bytes: &[u8], cursor: &mut usize) -> Result<u32, PackageError> {
    let slice = bytes
        .get(*cursor..*cursor + 4)
        .ok_or_else(|| PackageError::InvalidFormat("unexpected end of package".to_owned()))?;
    *cursor += 4;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn read_u64(bytes: &[u8], cursor: &mut usize) -> Result<u64, PackageError> {
    let slice = bytes
        .get(*cursor..*cursor + 8)
        .ok_or_else(|| PackageError::InvalidFormat("unexpected end of package".to_owned()))?;
    *cursor += 8;
    let mut arr = [0u8; 8];
    arr.copy_from_slice(slice);
    Ok(u64::from_le_bytes(arr))
}

fn read_str(bytes: &[u8], cursor: &mut usize) -> Result<String, PackageError> {
    let len = read_u32(bytes, cursor)? as usize;
    let slice = bytes
        .get(*cursor..*cursor + len)
        .ok_or_else(|| PackageError::InvalidFormat("truncated string in package".to_owned()))?;
    *cursor += len;
    std::str::from_utf8(slice)
        .map(str::to_owned)
        .map_err(|_| PackageError::InvalidFormat("invalid UTF-8 string in package".to_owned()))
}

pub fn capability_names(mask: u32) -> Vec<&'static str> {
    let table = [
        (0, "filesystem"),
        (1, "process"),
        (2, "stdin"),
        (3, "stdout"),
        (4, "stderr"),
        (5, "clock"),
        (6, "cli_args"),
    ];
    table
        .iter()
        .filter_map(|(bit, name)| ((mask & (1 << bit)) != 0).then_some(*name))
        .collect()
}

pub fn encode_package(pkg: &FlowPackage) -> Result<Vec<u8>, PackageError> {
    if pkg.name.is_empty() {
        return Err(PackageError::InvalidFormat(
            "package name cannot be empty".to_owned(),
        ));
    }
    parse_semver(&pkg.version)?;
    if !is_safe_relative_path(&pkg.entry) {
        return Err(PackageError::InvalidFormat(format!(
            "entry path {:?} must be safe and relative",
            pkg.entry
        )));
    }
    if pkg.capabilities & !0x7f != 0 {
        return Err(PackageError::InvalidFormat(format!(
            "unknown capability bits in 0x{:x}",
            pkg.capabilities
        )));
    }
    let mut files = pkg.files.clone();
    files.sort_by(|a, b| a.path.cmp(&b.path));
    let mut seen = BTreeSet::new();
    for file in &files {
        if !is_safe_relative_path(&file.path) {
            return Err(PackageError::InvalidFormat(format!(
                "file path {:?} must be safe and relative",
                file.path
            )));
        }
        if !seen.insert(file.path.clone()) {
            return Err(PackageError::InvalidFormat(format!(
                "duplicate file path {:?}",
                file.path
            )));
        }
    }
    if !seen.contains(&pkg.entry) {
        return Err(PackageError::InvalidFormat(format!(
            "entry file {:?} is not present in package files",
            pkg.entry
        )));
    }

    let mut out = Vec::new();
    out.extend_from_slice(PACKAGE_MAGIC);
    out.extend_from_slice(&pkg.pkg_format_version.to_le_bytes());
    out.extend_from_slice(&pkg.abi_version.to_le_bytes());
    out.extend_from_slice(&pkg.artifact_format_version.to_le_bytes());
    out.extend_from_slice(&pkg.capabilities.to_le_bytes());
    write_str(&mut out, &pkg.name);
    write_str(&mut out, &pkg.version);
    write_str(&mut out, &pkg.target);
    write_str(&mut out, &pkg.entry);
    out.extend_from_slice(&(files.len() as u32).to_le_bytes());
    for file in &files {
        write_str(&mut out, &file.path);
        let checksum = fnv1a64(&file.bytes);
        out.extend_from_slice(&checksum.to_le_bytes());
        out.extend_from_slice(&(file.bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(&file.bytes);
    }
    let payload_checksum = fnv1a64(&out);
    out.extend_from_slice(&payload_checksum.to_le_bytes());
    Ok(out)
}

pub fn decode_and_verify_package(
    bytes: &[u8],
    expected_abi: u16,
) -> Result<FlowPackage, PackageError> {
    if bytes.len() < 22 {
        return Err(PackageError::InvalidFormat(
            "package is truncated".to_owned(),
        ));
    }
    if &bytes[0..4] != PACKAGE_MAGIC {
        return Err(PackageError::InvalidFormat(
            "bad magic header (expected FLPK)".to_owned(),
        ));
    }
    let payload = &bytes[..bytes.len() - 8];
    let mut stored_bytes = [0u8; 8];
    stored_bytes.copy_from_slice(&bytes[bytes.len() - 8..]);
    let stored_checksum = u64::from_le_bytes(stored_bytes);
    if fnv1a64(payload) != stored_checksum {
        return Err(PackageError::ChecksumMismatch);
    }

    let mut cursor = 4usize;
    let pkg_format_version = read_u16(payload, &mut cursor)?;
    if pkg_format_version != PKG_FORMAT_VERSION {
        return Err(PackageError::InvalidFormat(format!(
            "unsupported package format version {pkg_format_version}"
        )));
    }
    let abi_version = read_u16(payload, &mut cursor)?;
    if abi_version != expected_abi {
        return Err(PackageError::AbiMismatch {
            expected: expected_abi,
            found: abi_version,
        });
    }
    let artifact_format_version = read_u16(payload, &mut cursor)?;
    if artifact_format_version != 1 && artifact_format_version != 2 {
        return Err(PackageError::InvalidFormat(format!(
            "unsupported artifact format version {artifact_format_version}"
        )));
    }
    let capabilities = read_u32(payload, &mut cursor)?;
    if capabilities & !0x7f != 0 {
        return Err(PackageError::InvalidFormat(format!(
            "unknown capability bits in 0x{capabilities:x}"
        )));
    }
    let name = read_str(payload, &mut cursor)?;
    let version = read_str(payload, &mut cursor)?;
    parse_semver(&version)?;
    let target = read_str(payload, &mut cursor)?;
    let entry = read_str(payload, &mut cursor)?;
    if !is_safe_relative_path(&entry) {
        return Err(PackageError::InvalidFormat(format!(
            "unsafe entry path {entry:?}"
        )));
    }
    let file_count = read_u32(payload, &mut cursor)? as usize;
    let mut files = Vec::new();
    let mut seen = BTreeSet::new();
    for _ in 0..file_count {
        let path = read_str(payload, &mut cursor)?;
        if !is_safe_relative_path(&path) {
            return Err(PackageError::InvalidFormat(format!(
                "unsafe file path {path:?}"
            )));
        }
        if !seen.insert(path.clone()) {
            return Err(PackageError::InvalidFormat(format!(
                "duplicate file path {path:?}"
            )));
        }
        let checksum = read_u64(payload, &mut cursor)?;
        let len = read_u32(payload, &mut cursor)? as usize;
        let data = payload
            .get(cursor..cursor + len)
            .ok_or_else(|| PackageError::InvalidFormat("truncated file entry".to_owned()))?
            .to_vec();
        cursor += len;
        if fnv1a64(&data) != checksum {
            return Err(PackageError::FileChecksumMismatch { path });
        }
        files.push(PackageFile {
            path,
            checksum,
            bytes: data,
        });
    }
    if cursor != payload.len() {
        return Err(PackageError::InvalidFormat(
            "trailing bytes in package".to_owned(),
        ));
    }
    let entry_file = files
        .iter()
        .find(|f| f.path == entry)
        .ok_or_else(|| PackageError::InvalidFormat(format!("entry file {entry:?} missing")))?;
    artifact::decode(&entry_file.bytes)
        .map_err(|err| PackageError::InvalidFormat(format!("invalid entry artifact: {err}")))?;
    Ok(FlowPackage {
        pkg_format_version,
        abi_version,
        artifact_format_version,
        capabilities,
        name,
        version,
        target,
        entry,
        files,
    })
}

pub fn check_upgrade_compat(
    old_pkg: &FlowPackage,
    new_pkg: &FlowPackage,
) -> Result<UpgradeReport, PackageError> {
    if old_pkg.name != new_pkg.name {
        return Err(PackageError::InvalidFormat(format!(
            "cannot compare different packages ({:?} vs {:?})",
            old_pkg.name, new_pkg.name
        )));
    }
    let old_ver = parse_semver(&old_pkg.version)?;
    let new_ver = parse_semver(&new_pkg.version)?;
    let relation = match new_ver.cmp(&old_ver) {
        std::cmp::Ordering::Greater => UpgradeRelation::Upgrade,
        std::cmp::Ordering::Equal => UpgradeRelation::SameVersion,
        std::cmp::Ordering::Less => UpgradeRelation::Downgrade,
    };
    let added_mask = new_pkg.capabilities & !old_pkg.capabilities;
    Ok(UpgradeReport {
        relation,
        abi_changed: old_pkg.abi_version != new_pkg.abi_version,
        newly_requested_capabilities: capability_names(added_mask),
    })
}

pub fn pack_project(
    entry_or_manifest: &Path,
    name_override: Option<&str>,
    version_override: Option<&str>,
    release_strip_debug: bool,
) -> Result<FlowPackage, PackageError> {
    let is_manifest = entry_or_manifest
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n == "flowapp.toml");
    let (name, version, entry_path, ui_asset) = if is_manifest {
        let manifest = AppManifest::load(entry_or_manifest)
            .map_err(|err| PackageError::Build(err.to_string()))?;
        let dir = entry_or_manifest.parent().unwrap_or_else(|| Path::new("."));
        let canon_dir = fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
        let ui = manifest.ui.as_deref().and_then(|abs| {
            let rel = abs
                .strip_prefix(&canon_dir)
                .or_else(|_| abs.strip_prefix(dir))
                .ok()?;
            Some((rel.to_string_lossy().into_owned(), abs.to_path_buf()))
        });
        (
            name_override.unwrap_or(&manifest.name).to_owned(),
            version_override.unwrap_or(&manifest.version).to_owned(),
            manifest.entry,
            ui,
        )
    } else {
        let default_name = entry_or_manifest
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("flowapp");
        (
            name_override.unwrap_or(default_name).to_owned(),
            version_override.unwrap_or("0.1.0").to_owned(),
            entry_or_manifest.to_path_buf(),
            None,
        )
    };
    parse_semver(&version)?;

    let checked =
        compiler::check_project(&entry_path).map_err(|err| PackageError::Build(err.to_string()))?;
    let compiled = compiler::compile(&checked, Backend::BytecodeV1)
        .map_err(|err| PackageError::Build(err.to_string()))?;
    let raw_bytes = compiled
        .as_bytes()
        .ok_or_else(|| PackageError::Build("backend did not emit bytecode artifact".to_owned()))?;
    let artifact_bytes = if release_strip_debug {
        artifact::strip_debug_bytes(raw_bytes)
            .map_err(|err| PackageError::Build(err.to_string()))?
    } else {
        raw_bytes.to_vec()
    };
    let _decoded =
        artifact::decode(&artifact_bytes).map_err(|err| PackageError::Build(err.to_string()))?;
    let artifact_format_version = u16::from_le_bytes([artifact_bytes[4], artifact_bytes[5]]);
    let capabilities = u32::from_le_bytes([
        artifact_bytes[8],
        artifact_bytes[9],
        artifact_bytes[10],
        artifact_bytes[11],
    ]);

    let mut files = vec![PackageFile {
        path: "app.flowc".to_owned(),
        checksum: fnv1a64(&artifact_bytes),
        bytes: artifact_bytes,
    }];
    if let Some((rel, abs)) = ui_asset {
        let normalized = rel.replace('\\', "/");
        if is_safe_relative_path(&normalized) && abs.is_file() {
            let ui_bytes = fs::read(&abs).map_err(|err| PackageError::Io(err.to_string()))?;
            files.push(PackageFile {
                path: normalized,
                checksum: fnv1a64(&ui_bytes),
                bytes: ui_bytes,
            });
        }
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));

    Ok(FlowPackage {
        pkg_format_version: PKG_FORMAT_VERSION,
        abi_version: ABI_VERSION,
        artifact_format_version,
        capabilities,
        name,
        version,
        target: "portable-bytecode".to_owned(),
        entry: "app.flowc".to_owned(),
        files,
    })
}

pub fn format_package_info(pkg: &FlowPackage) -> String {
    let caps = capability_names(pkg.capabilities);
    let caps_text = if caps.is_empty() {
        "none".to_owned()
    } else {
        caps.join(", ")
    };
    let mut out = format!(
        "package: {} {}\nformat: FLPK v{}\nabi: v{} (artifact v{})\ntarget: {}\nentry: {}\ncapabilities: {caps_text}\nfiles ({}):\n",
        pkg.name,
        pkg.version,
        pkg.pkg_format_version,
        pkg.abi_version,
        pkg.artifact_format_version,
        pkg.target,
        pkg.entry,
        pkg.files.len()
    );
    for file in &pkg.files {
        out.push_str(&format!(
            "  - {} ({} bytes, fnv1a={:016x})\n",
            file.path,
            file.bytes.len(),
            file.checksum
        ));
    }
    out
}

/// Scaffolds a runnable FlowCode CLI or Flowork OS Slint-ready app project.
pub fn scaffold_project(template: &str, dir: &Path, name: &str) -> Result<(), PackageError> {
    if name.trim().is_empty() {
        return Err(PackageError::InvalidFormat(
            "project name cannot be empty".to_owned(),
        ));
    }
    if dir.exists() {
        let mut entries = fs::read_dir(dir).map_err(|e| PackageError::Io(e.to_string()))?;
        if entries.next().is_some() {
            return Err(PackageError::Io(format!(
                "target directory {:?} is not empty",
                dir
            )));
        }
    }
    fs::create_dir_all(dir).map_err(|e| PackageError::Io(e.to_string()))?;

    match template {
        "cli" => {
            fs::write(
                dir.join("main.flow"),
                format!(
                    "use io\n\n@greet name:string\n    \"Hello from $name!\" -> io.show\n\n@main\n    \"{name}\" -> greet\n"
                ),
            )
            .map_err(|e| PackageError::Io(e.to_string()))?;
            fs::write(
                dir.join("test_main.flow"),
                "use debug\n\n#[test]\n@sample_passes\n    1 + 1 == 2 -> debug.assert\n",
            )
            .map_err(|e| PackageError::Io(e.to_string()))?;
            fs::write(
                dir.join("README.md"),
                format!(
                    "# {name}\n\n```sh\nflowcode run main.flow\nflowcode test .\nflowcode build main.flow -o dist.flowc\nflowcode pkg pack main.flow -o {name}.flowpkg\n```\n"
                ),
            )
            .map_err(|e| PackageError::Io(e.to_string()))?;
        }
        "app" => {
            fs::create_dir_all(dir.join("ui")).map_err(|e| PackageError::Io(e.to_string()))?;
            fs::write(
                dir.join("flowapp.toml"),
                format!(
                    "name = \"{name}\"\nversion = \"0.1.0\"\nentry = \"main.flow\"\nui = \"ui/app.slint\"\ncapabilities = [\"stdout\", \"stderr\"]\n"
                ),
            )
            .map_err(|e| PackageError::Io(e.to_string()))?;
            fs::write(
                dir.join("main.flow"),
                format!(
                    "use io\n\n@increment value:int\n    value + 1 -> back\n\n@main\n    \"{name} ready\" -> io.show\n"
                ),
            )
            .map_err(|e| PackageError::Io(e.to_string()))?;
            fs::write(
                dir.join("ui/app.slint"),
                format!(
                    "export component MainWindow inherits Window {{\n    title: \"{name}\";\n    in-out property <int> count: 0;\n    callback increment();\n    VerticalBox {{\n        Text {{ text: \"Count: \" + root.count; }}\n        Button {{ text: \"+1\"; clicked => {{ root.increment(); }} }}\n    }}\n}}\n"
                ),
            )
            .map_err(|e| PackageError::Io(e.to_string()))?;
            fs::write(
                dir.join("test_app.flow"),
                "use debug\n\n#[test]\n@app_sanity\n    true -> debug.assert\n",
            )
            .map_err(|e| PackageError::Io(e.to_string()))?;
            fs::write(
                dir.join("README.md"),
                format!(
                    "# {name}\n\n```sh\nflowcode app check flowapp.toml\nflowcode app run flowapp.toml\nflowcode app test flowapp.toml\nflowcode pkg pack flowapp.toml -o {name}.flowpkg\n```\n"
                ),
            )
            .map_err(|e| PackageError::Io(e.to_string()))?;
        }
        other => {
            return Err(PackageError::InvalidFormat(format!(
                "unknown template {other:?}; choose \"cli\" or \"app\""
            )));
        }
    }
    Ok(())
}
