use crate::registry::Registry;
use crate::resolver::Resolution;
use crate::Manifest;
use colored::Colorize;

pub struct Finding {
    pub name: String,
    pub version: String,
    pub advisory: String,
    pub chains: Vec<String>,
}

/// Every resolved package version that carries a registry advisory.
pub fn findings(root: &Manifest, res: &Resolution, reg: &Registry) -> Vec<Finding> {
    let mut out = Vec::new();
    for (name, ver) in &res.packages {
        if let Some(text) = reg.advisory(name, ver) {
            out.push(Finding {
                name: name.clone(),
                version: ver.to_string(),
                advisory: text,
                chains: crate::advisory_chains(root, res, name),
            });
        }
    }
    out
}

/// One yellow warning per advisory version left in a successful resolution.
pub fn warn_advisories(root: &Manifest, res: &Resolution, reg: &Registry) {
    for finding in findings(root, res, reg) {
        println!(
            "{}",
            format!(
                "  ⚠ {}@{} has a known advisory (run `pincer audit`)",
                finding.name, finding.version
            )
            .yellow()
        );
    }
}

pub fn audit() -> anyhow::Result<()> {
    let root = crate::load_project_manifest()?;
    let reg = crate::load_registry_from_env()?;
    let res = crate::resolver::resolve(&root, &reg);
    if !res.errors.is_empty() {
        crate::fail(&res.errors);
    }

    let found = findings(&root, &res, &reg);
    if found.is_empty() {
        println!(
            "pincer {} no known advisories ({} packages checked)",
            "✔".green(),
            res.packages.len()
        );
        return Ok(());
    }

    for finding in &found {
        println!(
            "{}",
            format!(
                "  ✘ {}@{}  {}",
                finding.name, finding.version, finding.advisory
            )
            .red()
        );
        for chain in &finding.chains {
            println!("{}", format!("      pulled in by: {chain}").dimmed());
        }
    }
    anyhow::bail!("{} advisory finding(s)", found.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn sample(version: &str) -> (Manifest, Resolution, Registry) {
        let root = Manifest {
            name: "root".to_string(),
            version: "0.1.0".to_string(),
            dependencies: BTreeMap::from([("pkg".to_string(), "^1.0.0".to_string())]),
        };
        let mut packages = BTreeMap::new();
        packages.insert("pkg".to_string(), semver::Version::parse(version).unwrap());
        let mut edges = BTreeMap::new();
        edges.insert("root".to_string(), vec!["pkg".to_string()]);
        let res = Resolution {
            packages,
            edges,
            errors: Vec::new(),
        };
        let reg = Registry::from_json(
            r#"{"pkg":{"1.0.0":{"advisory":"old bug, fixed in 1.1.0"},"1.1.0":{}}}"#,
        )
        .unwrap();
        (root, res, reg)
    }

    #[test]
    fn advisory_finding_only_for_vulnerable_version() {
        let (root, res, reg) = sample("1.0.0");
        let found = findings(&root, &res, &reg);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "pkg");
        assert_eq!(found[0].version, "1.0.0");
        assert!(found[0].advisory.contains("old bug"));
        assert_eq!(found[0].chains, vec!["root@0.1.0 -> pkg@1.0.0"]);

        let (root, res, reg) = sample("1.1.0");
        assert!(findings(&root, &res, &reg).is_empty());
    }
}
