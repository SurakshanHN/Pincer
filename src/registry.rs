use anyhow::Context;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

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
    #[serde(default)]
    tarball: Option<String>,
    #[serde(default)]
    sha256: Option<String>,
    #[serde(default)]
    advisory: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct PackageMeta {
    pub tarball: Option<String>,
    pub sha256: Option<String>,
    pub advisory: Option<String>,
}

#[derive(Debug, Clone)]
pub enum RegistrySource {
    Dir(PathBuf),
    Url(String),
}

impl Default for RegistrySource {
    fn default() -> Self {
        RegistrySource::Dir(PathBuf::from("."))
    }
}

#[derive(Debug, Clone, Default)]
pub struct Registry {
    packages: BTreeMap<String, BTreeMap<semver::Version, BTreeMap<String, String>>>,
    meta: BTreeMap<String, BTreeMap<semver::Version, PackageMeta>>,
    source: RegistrySource,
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
    let mut reg = Registry::from_json(&raw)
        .with_context(|| format!("failed to parse registry at {}", index_path.display()))?;
    reg.source = RegistrySource::Dir(dir.to_path_buf());
    Ok(reg)
}

/// Load a registry from a directory path or an http(s) URL.
pub fn load_registry_source(input: &str) -> anyhow::Result<Registry> {
    if input.starts_with("http://") || input.starts_with("https://") {
        let base = input.trim_end_matches('/').to_string();
        let url = format!("{base}/index.json");
        let bytes = fetch_url(&url)?;
        let raw = String::from_utf8(bytes)
            .with_context(|| format!("registry index at {url} is not valid UTF-8"))?;
        let mut reg = Registry::from_json(&raw)
            .with_context(|| format!("failed to parse registry index at {url}"))?;
        reg.source = RegistrySource::Url(base);
        Ok(reg)
    } else {
        load_registry(Path::new(input))
    }
}

fn fetch_url(url: &str) -> anyhow::Result<Vec<u8>> {
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(10))
        .build();
    let resp = agent
        .get(url)
        .call()
        .map_err(|e| anyhow::anyhow!("failed to fetch {url}: {e} (check PINCER_REGISTRY)"))?;
    let mut buf = Vec::new();
    resp.into_reader()
        .read_to_end(&mut buf)
        .with_context(|| format!("failed to read response from {url} (check PINCER_REGISTRY)"))?;
    Ok(buf)
}

impl Registry {
    pub fn from_json(raw: &str) -> anyhow::Result<Self> {
        let parsed: BTreeMap<String, BTreeMap<String, RegistryVersion>> =
            serde_json::from_str(raw)?;
        let mut packages = BTreeMap::new();
        let mut meta = BTreeMap::new();
        for (name, versions_map) in parsed {
            let mut parsed_versions = BTreeMap::new();
            let mut parsed_meta = BTreeMap::new();
            for (ver_str, entry) in versions_map {
                let ver = semver::Version::parse(&ver_str)
                    .with_context(|| format!("invalid semver '{ver_str}' for '{name}'"))?;
                parsed_versions.insert(ver.clone(), entry.dependencies);
                parsed_meta.insert(
                    ver,
                    PackageMeta {
                        tarball: entry.tarball,
                        sha256: entry.sha256,
                        advisory: entry.advisory,
                    },
                );
            }
            packages.insert(name.clone(), parsed_versions);
            meta.insert(name, parsed_meta);
        }
        Ok(Self {
            packages,
            meta,
            source: RegistrySource::default(),
        })
    }

    pub fn versions(&self, name: &str) -> Vec<semver::Version> {
        self.packages
            .get(name)
            .map(|m| m.keys().cloned().collect())
            .unwrap_or_default()
    }

    /// All registry package names, sorted.
    pub fn packages(&self) -> Vec<String> {
        self.packages.keys().cloned().collect()
    }

    /// Highest published version of a package, if it exists.
    pub fn latest(&self, name: &str) -> Option<semver::Version> {
        self.packages
            .get(name)
            .and_then(|m| m.keys().next_back().cloned())
    }

    pub fn deps(&self, name: &str, v: &semver::Version) -> BTreeMap<String, String> {
        self.packages
            .get(name)
            .and_then(|m| m.get(v))
            .cloned()
            .unwrap_or_default()
    }

    pub fn tarball(&self, name: &str, v: &semver::Version) -> Option<String> {
        self.meta
            .get(name)
            .and_then(|m| m.get(v))
            .and_then(|m| m.tarball.clone())
    }

    pub fn sha256(&self, name: &str, v: &semver::Version) -> Option<String> {
        self.meta
            .get(name)
            .and_then(|m| m.get(v))
            .and_then(|m| m.sha256.clone())
    }

    /// Security advisory text for a package version, if the registry has one.
    pub fn advisory(&self, name: &str, v: &semver::Version) -> Option<String> {
        self.meta
            .get(name)
            .and_then(|m| m.get(v))
            .and_then(|m| m.advisory.clone())
    }

    /// Fetch the bytes of a registry-relative path from the same source.
    pub fn fetch(&self, rel: &str) -> anyhow::Result<Vec<u8>> {
        match &self.source {
            RegistrySource::Dir(dir) => {
                let path = dir.join(rel);
                fs::read(&path)
                    .with_context(|| format!("failed to read {} (check PINCER_REGISTRY)", path.display()))
            }
            RegistrySource::Url(base) => {
                let url = format!("{base}/{}", rel.trim_start_matches('/'));
                fetch_url(&url)
            }
        }
    }
}
