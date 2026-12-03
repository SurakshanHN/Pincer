use crate::registry::Registry;
use anyhow::Context;
use colored::Colorize;
use flate2::read::GzDecoder;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path};
use tar::Archive;

pub const MODULES_DIR: &str = "pincer_modules";

pub struct InstallOutcome {
    pub bytes: u64,
    pub sha256: Option<String>,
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

pub fn install_one(name: &str, version: &str, deps: &[String]) -> anyhow::Result<()> {
    let dir = Path::new(MODULES_DIR).join(format!("{name}@{version}"));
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
}
