use crate::registry::Registry;
use anyhow::Context;
use colored::Colorize;
use flate2::read::GzDecoder;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Component, Path};
use tar::Archive;

pub const MODULES_DIR: &str = "pincer_modules";

#[allow(dead_code)]
pub struct InstallOutcome {
    pub bytes: u64,
    pub sha256: Option<String>,
}

pub enum VerifyMode {
    Registry,
    Locked(BTreeMap<String, String>),
}

#[derive(Debug)]
pub struct InstallSummary {
    pub added: usize,
    pub removed: usize,
    pub unchanged: usize,
    pub bytes: u64,
    pub hashes: BTreeMap<String, String>,
}

struct Pending {
    name: String,
    version: String,
    deps: Vec<String>,
    bytes: Vec<u8>,
    sha256: Option<String>,
    metadata_only: bool,
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for byte in digest {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

pub fn human_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

fn install_one_at(
    base: &Path,
    name: &str,
    version: &str,
    deps: &[String],
) -> anyhow::Result<()> {
    let dir = base.join(format!("{name}@{version}"));
    if dir.exists() {
        fs::remove_dir_all(&dir)
            .with_context(|| format!("failed to clear {}", dir.display()))?;
    }
    fs::create_dir_all(&dir).with_context(|| format!("failed to create {}", dir.display()))?;

    let meta = serde_json::json!({
        "name": name,
        "version": version,
        "dependencies": deps,
    });
    let mut raw = serde_json::to_string_pretty(&meta)?;
    raw.push('\n');
    fs::write(dir.join("pincer-meta.json"), raw)
        .with_context(|| format!("failed to write metadata in {}", dir.display()))
}

pub fn install_one(name: &str, version: &str, deps: &[String]) -> anyhow::Result<()> {
    install_one_at(Path::new(MODULES_DIR), name, version, deps)
}

#[allow(dead_code)]
pub fn install_from_registry(
    reg: &Registry,
    name: &str,
    version: &semver::Version,
    deps: &[String],
    expected_sha: Option<&str>,
) -> anyhow::Result<InstallOutcome> {
    let version_str = version.to_string();
    let tarball = match reg.tarball(name, version) {
        Some(tarball) => tarball,
        None => {
            println!(
                "  {} no tarball for {name}@{version_str}; installing metadata only",
                "⚠".yellow()
            );
            install_one(name, &version_str, deps)?;
            return Ok(InstallOutcome {
                bytes: 0,
                sha256: None,
            });
        }
    };

    let bytes = reg.fetch(&tarball)?;
    let actual = sha256_hex(&bytes);
    let expected = expected_sha
        .map(|s| s.to_string())
        .or_else(|| reg.sha256(name, version));
    if let Some(expected) = &expected {
        if !expected.eq_ignore_ascii_case(&actual) {
            anyhow::bail!(
                "sha256 mismatch for {name}@{version_str}: expected {expected}, got {actual}"
            );
        }
    }

    let dir = Path::new(MODULES_DIR).join(format!("{name}@{version_str}"));
    if dir.exists() {
        fs::remove_dir_all(&dir)
            .with_context(|| format!("failed to clear {}", dir.display()))?;
    }
    fs::create_dir_all(&dir).with_context(|| format!("failed to create {}", dir.display()))?;
    extract_tarball(&bytes, &dir)?;

    let mark = if expected.is_some() {
        "✔".green().to_string()
    } else {
        "-".yellow().to_string()
    };
    println!(
        "  {} {:<19} {:>7}   sha256 {mark}",
        "↓".green(),
        format!("{name}@{version_str}"),
        human_size(bytes.len() as u64)
    );
    Ok(InstallOutcome {
        bytes: bytes.len() as u64,
        sha256: Some(actual),
    })
}

/// Download and verify every missing package first, then extract and prune.
pub fn install_pipeline(
    reg: &Registry,
    packages: &BTreeMap<String, semver::Version>,
    edges: &BTreeMap<String, Vec<String>>,
    mode: &VerifyMode,
) -> anyhow::Result<InstallSummary> {
    install_pipeline_at(Path::new(MODULES_DIR), reg, packages, edges, mode)
}

pub fn install_pipeline_at(
    base: &Path,
    reg: &Registry,
    packages: &BTreeMap<String, semver::Version>,
    edges: &BTreeMap<String, Vec<String>>,
    mode: &VerifyMode,
) -> anyhow::Result<InstallSummary> {
    let mut pending: Vec<Pending> = Vec::new();
    let mut hashes = BTreeMap::new();
    let mut unchanged = 0usize;
    let mut bytes_total = 0u64;

    for (name, ver) in packages {
        let version = ver.to_string();
        let deps = edges.get(name).cloned().unwrap_or_default();
        let expected = match mode {
            VerifyMode::Registry => reg.sha256(name, ver),
            VerifyMode::Locked(map) => map.get(name).cloned(),
        };
        if let Some(sha) = &expected {
            hashes.insert(name.clone(), sha.clone());
        }

        let dir = base.join(format!("{name}@{version}"));
        if dir.exists() {
            println!(
                "  {} {:<19} already installed",
                "=".dimmed(),
                format!("{name}@{version}")
            );
            unchanged += 1;
            continue;
        }

        let locked_without_hash = matches!(mode, VerifyMode::Locked(_)) && expected.is_none();
        if let Some(tarball) = reg.tarball(name, ver) {
            if !locked_without_hash {
                let bytes = reg.fetch(&tarball)?;
                let actual = sha256_hex(&bytes);
                if let Some(exp) = &expected {
                    if !exp.eq_ignore_ascii_case(&actual) {
                        anyhow::bail!(
                            "sha256 mismatch for {name}@{version}: expected {exp}, got {actual}"
                        );
                    }
                }
                let mark = if expected.is_some() {
                    "✔".green().to_string()
                } else {
                    "-".yellow().to_string()
                };
                println!(
                    "  {} {:<19} {:>7}   sha256 {mark}",
                    "↓".green(),
                    format!("{name}@{version}"),
                    human_size(bytes.len() as u64)
                );
                bytes_total += bytes.len() as u64;
                pending.push(Pending {
                    name: name.clone(),
                    version,
                    deps,
                    bytes,
                    sha256: Some(actual),
                    metadata_only: false,
                });
                continue;
            }
        }

        println!(
            "  {} no tarball or lock hash for {name}@{version}; installing metadata only",
            "⚠".yellow()
        );
        pending.push(Pending {
            name: name.clone(),
            version,
            deps,
            bytes: Vec::new(),
            sha256: None,
            metadata_only: true,
        });
    }

    let mut added = 0usize;
    for item in &pending {
        if item.metadata_only {
            install_one_at(base, &item.name, &item.version, &item.deps)?;
        } else {
            let dir = base.join(format!("{}@{}", item.name, item.version));
            if dir.exists() {
                fs::remove_dir_all(&dir)
                    .with_context(|| format!("failed to clear {}", dir.display()))?;
            }
            fs::create_dir_all(&dir)
                .with_context(|| format!("failed to create {}", dir.display()))?;
            extract_tarball(&item.bytes, &dir)?;
        }
        if let Some(sha) = &item.sha256 {
            hashes.insert(item.name.clone(), sha.clone());
        }
        added += 1;
    }

    let removed = prune_modules_at(base, packages)?;
    Ok(InstallSummary {
        added,
        removed,
        unchanged,
        bytes: bytes_total,
        hashes,
    })
}

pub fn prune_modules_at(
    base: &Path,
    packages: &BTreeMap<String, semver::Version>,
) -> anyhow::Result<usize> {
    if !base.exists() {
        return Ok(0);
    }
    let mut keep = BTreeSet::new();
    for (name, ver) in packages {
        keep.insert(format!("{name}@{ver}"));
    }

    let mut entries = Vec::new();
    for entry in fs::read_dir(base).with_context(|| format!("failed to read {}", base.display()))? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            if let Some(name) = entry.file_name().to_str() {
                entries.push(name.to_string());
            }
        }
    }
    entries.sort();

    let mut removed = 0usize;
    for name in entries {
        if !keep.contains(&name) {
            fs::remove_dir_all(base.join(&name))
                .with_context(|| format!("failed to remove {}", name))?;
            println!("  {} removed {name}", "✘".red());
            removed += 1;
        }
    }
    Ok(removed)
}

pub fn extract_tarball(bytes: &[u8], dest: &Path) -> anyhow::Result<()> {
    let mut archive = Archive::new(GzDecoder::new(bytes));
    let entries = archive
        .entries()
        .with_context(|| format!("failed to read tarball for {}", dest.display()))?;
    for entry in entries {
        let mut entry = entry.context("failed to read tarball entry")?;
        let path = entry
            .path()
            .context("failed to read tarball entry path")?
            .into_owned();
        if !safe_relative(&path) {
            anyhow::bail!("refusing unsafe tarball entry: {}", path.display());
        }
        let out = dest.join(&path);
        if let Some(parent) = out.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("failed to create {}", parent.display()))?;
        }
        entry
            .unpack(&out)
            .with_context(|| format!("failed to extract {}", path.display()))?;
    }
    Ok(())
}

fn safe_relative(path: &Path) -> bool {
    !path.as_os_str().is_empty()
        && path
            .components()
            .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
}

pub fn print_tree(
    root: &str,
    root_version: &str,
    packages: &BTreeMap<String, semver::Version>,
    edges: &BTreeMap<String, Vec<String>>,
) {
    println!("{root}@{root_version}");
    let mut path = vec![root.to_string()];
    print_children(root, "", packages, edges, &mut path);
}

fn print_children(
    node: &str,
    prefix: &str,
    packages: &BTreeMap<String, semver::Version>,
    edges: &BTreeMap<String, Vec<String>>,
    path: &mut Vec<String>,
) {
    let deps = edges.get(node).cloned().unwrap_or_default();
    for (i, dep) in deps.iter().enumerate() {
        let last = i + 1 == deps.len();
        let branch = if last { "└── " } else { "├── " };
        let label = match packages.get(dep) {
            Some(ver) => format!("{dep}@{ver}"),
            None => dep.clone(),
        };
        println!("{prefix}{branch}{label}");

        if path.contains(dep) {
            continue;
        }
        let next_prefix = format!("{prefix}{}", if last { "    " } else { "│   " });
        path.push(dep.clone());
        print_children(dep, &next_prefix, packages, edges, path);
        path.pop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::load_registry;
    use flate2::write::GzEncoder;
    use flate2::Compression;
    use std::io::Write;

    #[test]
    fn sha256_known_bytes() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn extraction_rejects_path_traversal() {
        let name = format!("../escape-{}.txt", std::process::id());
        let mut tar_bytes = Vec::new();
        {
            let mut builder = tar::Builder::new(&mut tar_bytes);
            let data = b"owned";
            let mut header = tar::Header::new_gnu();
            let raw = name.as_bytes();
            header.as_old_mut().name[..raw.len()].copy_from_slice(raw);
            header.set_size(data.len() as u64);
            header.set_mode(0o644);
            header.set_cksum();
            builder.append(&header, &data[..]).unwrap();
            builder.finish().unwrap();
        }
        let mut gz = Vec::new();
        {
            let mut encoder = GzEncoder::new(&mut gz, Compression::default());
            encoder.write_all(&tar_bytes).unwrap();
            encoder.finish().unwrap();
        }

        let dest = std::env::temp_dir().join(format!("pincer-extract-{}", std::process::id()));
        fs::create_dir_all(&dest).unwrap();
        assert!(extract_tarball(&gz, &dest).is_err());
        assert!(!dest.parent().unwrap().join(name.trim_start_matches("../")).exists());
        let _ = fs::remove_dir_all(&dest);
    }

    #[test]
    fn pruning_removes_folders_not_resolved() {
        let base = std::env::temp_dir().join(format!("pincer-prune-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("keep@1.0.0")).unwrap();
        fs::create_dir_all(base.join("drop@0.1.0")).unwrap();

        let mut packages = BTreeMap::new();
        packages.insert("keep".to_string(), semver::Version::new(1, 0, 0));

        let removed = prune_modules_at(&base, &packages).unwrap();
        assert_eq!(removed, 1);
        assert!(base.join("keep@1.0.0").exists());
        assert!(!base.join("drop@0.1.0").exists());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn bad_hash_leaves_modules_untouched() {
        let root = std::env::temp_dir().join(format!("pincer-atomic-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let regdir = root.join("registry");
        let pkgdir = regdir.join("packages");
        fs::create_dir_all(&pkgdir).unwrap();
        let base = root.join("modules");
        fs::create_dir_all(base.join("keep@9.9.9")).unwrap();
        fs::write(base.join("keep@9.9.9/marker"), b"x").unwrap();

        let good = b"good-tarball-bytes".to_vec();
        let bad = b"bad-tarball-bytes".to_vec();
        fs::write(pkgdir.join("a-1.0.0.tar.gz"), &good).unwrap();
        fs::write(pkgdir.join("b-1.0.0.tar.gz"), &bad).unwrap();
        let index = format!(
            r#"{{"a":{{"1.0.0":{{"tarball":"packages/a-1.0.0.tar.gz","sha256":"{}"}}}},"b":{{"1.0.0":{{"tarball":"packages/b-1.0.0.tar.gz","sha256":"{}"}}}}}}"#,
            sha256_hex(&good),
            "0".repeat(64)
        );
        fs::write(regdir.join("index.json"), index).unwrap();
        let reg = load_registry(&regdir).unwrap();

        let mut packages = BTreeMap::new();
        packages.insert("a".to_string(), semver::Version::new(1, 0, 0));
        packages.insert("b".to_string(), semver::Version::new(1, 0, 0));
        let edges = BTreeMap::new();

        let err = install_pipeline_at(&base, &reg, &packages, &edges, &VerifyMode::Registry)
            .unwrap_err();
        assert!(err.to_string().contains("sha256 mismatch"));
        assert!(base.join("keep@9.9.9/marker").exists());
        assert!(!base.join("a@1.0.0").exists());
        assert!(!base.join("b@1.0.0").exists());
        let _ = fs::remove_dir_all(&root);
    }
}
