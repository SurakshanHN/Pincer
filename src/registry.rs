use anyhow::Context;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Manifest {
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub dependencies: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Deserialize)]
struct RegistryVersion {
    #[serde(default)]
    dependencies: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Default)]
pub struct Registry {
    packages: BTreeMap<String, BTreeMap<semver::Version, BTreeMap<String, String>>>,
}

pub fn load_manifest(path: &Path) -> anyhow::Result<Manifest> {
    let raw = fs::read_to_string(path)
        .with_context(|| format!("failed to read manifest at {}", path.display()))?;
    serde_json::from_str(&raw)
        .with_context(|| format!("failed to parse manifest at {}", path.display()))
}

pub fn load_registry(dir: &Path) -> anyhow::Result<Registry> {
    let index_path = dir.join("index.json");
    let raw = fs::read_to_string(&index_path)
        .with_context(|| format!("failed to read registry at {}", index_path.display()))?;
    Registry::from_json(&raw)
        .with_context(|| format!("failed to parse registry at {}", index_path.display()))
}

impl Registry {
    pub fn from_json(raw: &str) -> anyhow::Result<Self> {
        let parsed: BTreeMap<String, BTreeMap<String, RegistryVersion>> =
            serde_json::from_str(raw)?;
        let mut packages = BTreeMap::new();
        for (name, versions_map) in parsed {
            let mut parsed_versions = BTreeMap::new();
            for (ver_str, entry) in versions_map {
                let ver = semver::Version::parse(&ver_str)
                    .with_context(|| format!("invalid semver '{ver_str}' for '{name}'"))?;
                parsed_versions.insert(ver, entry.dependencies);
            }
            packages.insert(name, parsed_versions);
        }
        Ok(Self { packages })
    }

    pub fn versions(&self, name: &str) -> Vec<semver::Version> {
        self.packages
            .get(name)
            .map(|m| m.keys().cloned().collect())
            .unwrap_or_default()
    }

    pub fn deps(&self, name: &str, v: &semver::Version) -> BTreeMap<String, String> {
        self.packages
            .get(name)
            .and_then(|m| m.get(v))
            .cloned()
            .unwrap_or_default()
    }
}
