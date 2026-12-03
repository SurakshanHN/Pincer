use anyhow::Context;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

pub const MODULES_DIR: &str = "pincer_modules";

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
