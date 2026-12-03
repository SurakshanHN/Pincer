use crate::registry::{Manifest, Registry};
use colored::Colorize;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolveError {
    Missing { name: String, required_by: String },
    NoVersion { name: String, range: String, required_by: String },
    Conflict { name: String, requirers: Vec<(String, String)> },
    Cycle { path: Vec<String> },
}

impl fmt::Display for ResolveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let cross = "✘".red();
        match self {
            ResolveError::Missing { name, required_by } => {
                write!(f, "  {cross} Missing package {name} (required by {required_by})")
            }
            ResolveError::NoVersion { name, range, required_by } => {
                write!(
                    f,
                    "  {cross} No version of {name} matches {range} (required by {required_by})"
                )
            }
            ResolveError::Conflict { name, requirers } => {
                writeln!(f, "  {cross} Conflict on {name}")?;
                for (i, (who, range)) in requirers.iter().enumerate() {
                    if i + 1 == requirers.len() {
                        write!(f, "     {who} needs {range}")?;
                    } else {
                        writeln!(f, "     {who} needs {range}")?;
                    }
                }
                Ok(())
            }
            ResolveError::Cycle { path } => {
                write!(f, "  {cross} Dependency cycle: {}", path.join(" -> "))
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct Resolution {
    pub packages: BTreeMap<String, semver::Version>,
    pub edges: BTreeMap<String, Vec<String>>,
    pub errors: Vec<ResolveError>,
}

pub fn resolve(root: &Manifest, reg: &Registry) -> Resolution {
    let mut chosen: BTreeMap<String, semver::Version> = BTreeMap::new();
    let mut constraints: BTreeMap<String, Vec<(String, String)>>;

    loop {
        constraints = collect_constraints(root, &chosen, reg);
        let mut changed = false;

        // Drop packages no longer required by any active node.
        let stale: Vec<String> = chosen
            .keys()
            .filter(|k| !constraints.contains_key(*k))
            .cloned()
            .collect();
        for k in stale {
            chosen.remove(&k);
            changed = true;
        }

        for (dep, reqs) in &constraints {
            let versions = reg.versions(dep);
            if versions.is_empty() {
                if chosen.remove(dep).is_some() {
                    changed = true;
                }
                continue;
            }

            match pick_highest(&versions, reqs) {
                Some(best) => {
                    if chosen.get(dep) != Some(&best) {
                        chosen.insert(dep.clone(), best);
                        changed = true;
                    }
                }
                None => {
                    if chosen.remove(dep).is_some() {
                        changed = true;
                    }
                }
            }
        }

        if !changed {
            break;
        }
    }

    let mut errors = Vec::new();
    for (dep, reqs) in &constraints {
        let versions = reg.versions(dep);
        if versions.is_empty() {
            for (who, _) in reqs {
                errors.push(ResolveError::Missing {
                    name: dep.clone(),
                    required_by: who.clone(),
                });
            }
        } else if !chosen.contains_key(dep) {
            if reqs.len() == 1 {
                errors.push(ResolveError::NoVersion {
                    name: dep.clone(),
                    range: reqs[0].1.clone(),
                    required_by: reqs[0].0.clone(),
                });
            } else {
                errors.push(ResolveError::Conflict {
                    name: dep.clone(),
                    requirers: reqs.clone(),
                });
            }
        }
    }

    let mut edges: BTreeMap<String, Vec<String>> = BTreeMap::new();
    edges.insert(
        root.name.clone(),
        root.dependencies.keys().cloned().collect(),
    );
    for (pkg, ver) in &chosen {
        let deps = reg.deps(pkg, ver);
        edges.insert(pkg.clone(), deps.keys().cloned().collect());
    }

    detect_cycles(&root.name, &edges, &mut errors);

    Resolution {
        packages: chosen,
        edges,
        errors,
    }
}

fn collect_constraints(
    root: &Manifest,
    chosen: &BTreeMap<String, semver::Version>,
    reg: &Registry,
) -> BTreeMap<String, Vec<(String, String)>> {
    let mut out: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    let root_id = format!("{}@{}", root.name, root.version);
    for (dep, range) in &root.dependencies {
        out.entry(dep.clone())
            .or_default()
            .push((root_id.clone(), range.clone()));
    }
    for (pkg, ver) in chosen {
        let pkg_id = format!("{pkg}@{ver}");
        for (dep, range) in reg.deps(pkg, ver) {
            out.entry(dep)
                .or_default()
                .push((pkg_id.clone(), range));
        }
    }
    out
}

fn pick_highest(
    versions: &[semver::Version],
    reqs: &[(String, String)],
) -> Option<semver::Version> {
    let parsed: Vec<semver::VersionReq> = reqs
        .iter()
        .map(|(_, r)| semver::VersionReq::parse(r).ok())
        .collect::<Option<Vec<_>>>()?;

    versions
        .iter()
        .rev()
        .find(|v| parsed.iter().all(|req| req.matches(v)))
        .cloned()
}

fn detect_cycles(
    start: &str,
    edges: &BTreeMap<String, Vec<String>>,
    errors: &mut Vec<ResolveError>,
) {
    let mut state: BTreeMap<String, u8> = BTreeMap::new(); // 1 = visiting, 2 = visited
    let mut stack: Vec<String> = Vec::new();
    let mut seen_cycles: BTreeSet<Vec<String>> = BTreeSet::new();

    fn dfs(
        node: &str,
        edges: &BTreeMap<String, Vec<String>>,
        state: &mut BTreeMap<String, u8>,
        stack: &mut Vec<String>,
        seen_cycles: &mut BTreeSet<Vec<String>>,
        errors: &mut Vec<ResolveError>,
    ) {
        state.insert(node.to_string(), 1);
        stack.push(node.to_string());

        if let Some(neighbors) = edges.get(node) {
            for next in neighbors {
                match state.get(next).copied().unwrap_or(0) {
                    1 => {
                        if let Some(pos) = stack.iter().position(|s| s == next) {
                            let mut path = stack[pos..].to_vec();
                            path.push(next.clone());
                            if seen_cycles.insert(path.clone()) {
                                errors.push(ResolveError::Cycle { path });
                            }
                        }
                    }
                    0 if edges.contains_key(next) => {
                        dfs(next, edges, state, stack, seen_cycles, errors);
                    }
                    _ => {}
                }
            }
        }

        stack.pop();
        state.insert(node.to_string(), 2);
    }

    dfs(start, edges, &mut state, &mut stack, &mut seen_cycles, errors);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::{load_manifest, load_registry};
    use std::path::Path;

    fn repo_path(rel: &str) -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join(rel)
    }

    #[test]
    fn clean_resolve() {
        let reg = load_registry(&repo_path("registry")).unwrap();
        let root = load_manifest(&repo_path("examples/happy/pincer.json")).unwrap();
        let res = resolve(&root, &reg);

        assert!(res.errors.is_empty(), "unexpected errors: {:?}", res.errors);
        assert_eq!(res.packages["http-lib"], semver::Version::new(2, 1, 0));
        assert_eq!(res.packages["url-parser"], semver::Version::new(1, 4, 2));
        assert_eq!(res.packages["json-mini"], semver::Version::new(1, 1, 0));
        assert_eq!(res.packages["percent-enc"], semver::Version::new(1, 1, 0));
        assert_eq!(res.packages["ascii-util"], semver::Version::new(1, 2, 0));
        assert_eq!(res.edges["happy-app"], vec!["http-lib"]);
        assert_eq!(res.edges["url-parser"], vec!["percent-enc"]);
    }

    #[test]
    fn conflict_detection() {
        let reg = load_registry(&repo_path("registry")).unwrap();
        let root = load_manifest(&repo_path("examples/conflict/pincer.json")).unwrap();
        let res = resolve(&root, &reg);

        assert_eq!(res.errors.len(), 1);
        match &res.errors[0] {
            ResolveError::Conflict { name, requirers } => {
                assert_eq!(name, "url-parser");
                assert_eq!(
                    requirers,
                    &vec![
                        ("http-lib@2.1.0".to_string(), "^1.3.0".to_string()),
                        ("legacy-cli@1.0.0".to_string(), "^2.0.0".to_string()),
                    ]
                );
            }
            other => panic!("expected Conflict, got {other:?}"),
        }
    }

    #[test]
    fn cycle_detection() {
        let reg = load_registry(&repo_path("registry")).unwrap();
        let root = load_manifest(&repo_path("examples/cycle/pincer.json")).unwrap();
        let res = resolve(&root, &reg);

        assert_eq!(res.errors.len(), 1);
        match &res.errors[0] {
            ResolveError::Cycle { path } => {
                assert_eq!(path, &vec!["a", "b", "a"]);
            }
            other => panic!("expected Cycle, got {other:?}"),
        }
    }

    #[test]
    fn range_matching() {
        let reg = Registry::from_json(
            r#"{
                "caret": { "1.0.0": {}, "1.2.5": {}, "2.0.0": {} },
                "tilde": { "1.2.0": {}, "1.2.9": {}, "1.3.0": {} },
                "ge":    { "1.0.0": {}, "1.5.0": {}, "2.1.0": {} },
                "star":  { "0.1.0": {}, "3.4.5": {} },
                "exact": { "1.2.3": {}, "1.2.4": {} }
            }"#,
        )
        .unwrap();

        let mut deps = BTreeMap::new();
        deps.insert("caret".into(), "^1.0.0".into());
        deps.insert("tilde".into(), "~1.2.0".into());
        deps.insert("ge".into(), ">=1.5.0".into());
        deps.insert("star".into(), "*".into());
        deps.insert("exact".into(), "=1.2.3".into());

        let root = Manifest {
            name: "ranges-app".into(),
            version: "0.1.0".into(),
            dependencies: deps,
        };

        let res = resolve(&root, &reg);
        assert!(res.errors.is_empty(), "unexpected errors: {:?}", res.errors);
        assert_eq!(res.packages["caret"], semver::Version::new(1, 2, 5));
        assert_eq!(res.packages["tilde"], semver::Version::new(1, 2, 9));
        assert_eq!(res.packages["ge"], semver::Version::new(2, 1, 0));
        assert_eq!(res.packages["star"], semver::Version::new(3, 4, 5));
        assert_eq!(res.packages["exact"], semver::Version::new(1, 2, 3));
    }

    #[test]
    fn diamond_shared_dependency() {
        let reg = Registry::from_json(
            r#"{
                "b": { "1.0.0": { "dependencies": { "d": "^1.0.0" } } },
                "c": { "1.0.0": { "dependencies": { "d": "^1.2.0" } } },
                "d": { "1.0.0": {}, "1.2.0": {}, "1.3.0": {} }
            }"#,
        )
        .unwrap();

        let mut deps = BTreeMap::new();
        deps.insert("b".into(), "^1.0.0".into());
        deps.insert("c".into(), "^1.0.0".into());
        let root = Manifest {
            name: "diamond-app".into(),
            version: "0.1.0".into(),
            dependencies: deps,
        };

        let res = resolve(&root, &reg);
        assert!(res.errors.is_empty(), "unexpected errors: {:?}", res.errors);
        assert_eq!(res.packages.len(), 3);
        assert_eq!(res.packages["d"], semver::Version::new(1, 3, 0));
        assert_eq!(res.edges["b"], vec!["d"]);
        assert_eq!(res.edges["c"], vec!["d"]);
    }

    #[test]
    fn self_dependency_reports_cycle() {
        let reg = Registry::from_json(
            r#"{ "selfish": { "1.0.0": { "dependencies": { "selfish": "^1.0.0" } } } }"#,
        )
        .unwrap();

        let mut deps = BTreeMap::new();
        deps.insert("selfish".into(), "^1.0.0".into());
        let root = Manifest {
            name: "self-app".into(),
            version: "0.1.0".into(),
            dependencies: deps,
        };

        let res = resolve(&root, &reg);
        assert_eq!(res.errors.len(), 1);
        match &res.errors[0] {
            ResolveError::Cycle { path } => {
                assert_eq!(path, &vec!["selfish", "selfish"]);
            }
            other => panic!("expected Cycle, got {other:?}"),
        }
    }
}
