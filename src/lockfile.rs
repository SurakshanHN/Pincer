use crate::resolver::Resolution;
use anyhow::Context;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LockedPackage {
    pub version: String,
    #[serde(default)]
    pub dependencies: Vec<String>,
    #[serde(default)]
    pub sha256: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Lockfile {
    #[serde(default)]
    pub packages: BTreeMap<String, LockedPackage>,
}

pub fn load(path: &Path) -> anyhow::Result<Lockfile> {
    let raw = fs::read_to_string(path)
        .with_context(|| format!("failed to read lockfile at {}", path.display()))?;
    serde_json::from_str(&raw)
        .with_context(|| format!("failed to parse lockfile at {}", path.display()))
}

impl Lockfile {
    pub fn from_resolution(res: &Resolution) -> Self {
        let mut packages = BTreeMap::new();
        for (name, ver) in &res.packages {
            let mut deps = res.edges.get(name).cloned().unwrap_or_default();
            deps.retain(|d| res.packages.contains_key(d));
            packages.insert(
                name.clone(),
                LockedPackage {
                    version: ver.to_string(),
                    dependencies: deps,
                    sha256: None,
                },
            );
        }
        Self { packages }
    }

    pub fn from_resolution_with_hashes(
        res: &Resolution,
        hashes: &BTreeMap<String, String>,
    ) -> Self {
        let mut lock = Self::from_resolution(res);
        for (name, pkg) in lock.packages.iter_mut() {
            pkg.sha256 = hashes.get(name).cloned();
        }
        lock
    }

    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        let mut raw = serde_json::to_string_pretty(self)?;
        raw.push('\n');
        fs::write(path, raw)
            .with_context(|| format!("failed to write lockfile at {}", path.display()))
    }

    pub fn versions(&self) -> anyhow::Result<BTreeMap<String, semver::Version>> {
        self.packages
            .iter()
            .map(|(name, pkg)| {
                let ver = semver::Version::parse(&pkg.version).with_context(|| {
                    format!("invalid version '{}' for '{name}' in lockfile", pkg.version)
                })?;
                Ok((name.clone(), ver))
            })
            .collect()
    }

    pub fn edges(&self) -> BTreeMap<String, Vec<String>> {
        self.packages
            .iter()
            .map(|(name, pkg)| (name.clone(), pkg.dependencies.clone()))
            .collect()
    }
}
