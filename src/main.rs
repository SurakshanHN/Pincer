mod audit;
mod installer;
mod lockfile;
mod registry;
mod resolver;

use anyhow::Context;
use clap::{Parser, Subcommand};
use colored::Colorize;
use installer::VerifyMode;
use lockfile::Lockfile;
use registry::{load_manifest, load_registry_source, Manifest, Registry};
use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::Path;
use std::time::Instant;

const MANIFEST: &str = "pincer.json";
const LOCKFILE: &str = "pincer.lock.json";

#[derive(Parser)]
#[command(name = "pincer", version, about = "A minimal package manager prototype")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Create a pincer.json in the current directory
    Init,
    /// Resolve dependencies and report problems
    Check,
    /// Resolve, install into ./pincer_modules and write pincer.lock.json
    Install {
        /// Install exactly from pincer.lock.json without resolving
        #[arg(long)]
        frozen: bool,
    },
    /// Print the resolved dependency tree
    Tree,
    /// Show every dependency chain that pulls in a package
    Why { pkg: String },
    /// List every package in the registry
    List,
    /// Add a dependency (name or name@range)
    Add { spec: String },
    /// Remove a direct dependency
    Remove { name: String },
    /// Report known security advisories in the resolved tree
    Audit,
}

fn main() {
    let cli = Cli::parse();
    if let Err(err) = run(cli.command) {
        eprintln!("pincer {} {err:#}", "✘".red());
        std::process::exit(1);
    }
}

fn run(command: Command) -> anyhow::Result<()> {
    match command {
        Command::Init => init(),
        Command::Check => {
            let (_, res, _) = resolve_project()?;
            if !res.errors.is_empty() {
                fail(&res.errors);
            }
            println!("pincer {} {} packages resolved", "✔".green(), res.packages.len());
            Ok(())
        }
        Command::Install { frozen } => {
            if frozen {
                install_frozen()
            } else {
                install_fresh()
            }
        }
        Command::Tree => {
            let (root, res, _) = resolve_project()?;
            if !res.errors.is_empty() {
                fail(&res.errors);
            }
            installer::print_tree(&root.name, &root.version, &res.packages, &res.edges);
            Ok(())
        }
        Command::Why { pkg } => why(&pkg),
        Command::List => list(),
        Command::Add { spec } => add(&spec),
        Command::Remove { name } => remove(&name),
        Command::Audit => audit::audit(),
    }
}

fn init() -> anyhow::Result<()> {
    let path = Path::new(MANIFEST);
    if path.exists() {
        anyhow::bail!("{MANIFEST} already exists");
    }
    let name = env::current_dir()?
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("pincer")
        .to_string();
    let manifest = Manifest {
        name: name.clone(),
        version: "0.1.0".to_string(),
        dependencies: BTreeMap::new(),
    };
    write_manifest(&manifest)?;
    println!("pincer {} created {MANIFEST} for {name}", "✔".green());
    Ok(())
}

fn list() -> anyhow::Result<()> {
    let reg = load_registry_from_env()?;
    let names = reg.packages();
    if names.is_empty() {
        println!("pincer {} registry is empty", "✔".green());
        return Ok(());
    }
    for name in &names {
        let count = reg.versions(name).len();
        let latest = match reg.latest(name) {
            Some(ver) => ver.to_string(),
            None => "-".to_string(),
        };
        let plural = if count == 1 { "" } else { "s" };
        println!("  {:<13} {:<7} ({count} version{plural})", name, latest);
    }
    Ok(())
}

fn add(spec: &str) -> anyhow::Result<()> {
    let mut root = load_project_manifest()?;
    let reg = load_registry_from_env()?;
    let (name, given) = split_spec(spec);
    let latest = match reg.latest(&name) {
        Some(ver) => ver.to_string(),
        None => anyhow::bail!("unknown package '{name}' (not found in registry)"),
    };
    let range = given.unwrap_or_else(|| format!("^{latest}"));

    root.dependencies.insert(name.clone(), range.clone());
    let res = resolver::resolve(&root, &reg);
    if !res.errors.is_empty() {
        fail(&res.errors);
    }

    run_install(&root, &res, &reg, &VerifyMode::Registry)?;
    write_manifest(&root)?;
    println!("pincer {} added {name}@{range}", "✔".green());
    audit::warn_advisories(&root, &res, &reg);
    Ok(())
}

fn remove(name: &str) -> anyhow::Result<()> {
    let mut root = load_project_manifest()?;
    if root.dependencies.remove(name).is_none() {
        anyhow::bail!("'{name}' is not a direct dependency");
    }
    let reg = load_registry_from_env()?;
    let res = resolver::resolve(&root, &reg);
    if !res.errors.is_empty() {
        fail(&res.errors);
    }

    run_install(&root, &res, &reg, &VerifyMode::Registry)?;
    write_manifest(&root)?;
    println!("pincer {} removed {name}", "✔".green());
    Ok(())
}

fn split_spec(spec: &str) -> (String, Option<String>) {
    match spec.split_once('@') {
        Some((name, range)) if !range.is_empty() => (name.to_string(), Some(range.to_string())),
        Some((name, _)) => (name.to_string(), None),
        None => (spec.to_string(), None),
    }
}

fn install_fresh() -> anyhow::Result<()> {
    let (root, res, reg) = resolve_project()?;
    if !res.errors.is_empty() {
        fail(&res.errors);
    }
    run_install(&root, &res, &reg, &VerifyMode::Registry)?;
    audit::warn_advisories(&root, &res, &reg);
    Ok(())
}

fn install_frozen() -> anyhow::Result<()> {
    let root = load_project_manifest()?;
    if !Path::new(LOCKFILE).exists() {
        anyhow::bail!("{LOCKFILE} not found; run `pincer install` first");
    }
    let lock = lockfile::load(Path::new(LOCKFILE))?;
    let packages = lock.versions()?;
    let reg = load_registry_from_env()?;

    let mut edges = lock.edges();
    let root_deps = root
        .dependencies
        .keys()
        .filter(|d| lock.packages.contains_key(*d))
        .cloned()
        .collect();
    edges.insert(root.name.clone(), root_deps);

    let hashes: BTreeMap<String, String> = lock
        .packages
        .iter()
        .filter_map(|(name, pkg)| pkg.sha256.clone().map(|sha| (name.clone(), sha)))
        .collect();
    let res = resolver::Resolution {
        packages,
        edges,
        errors: Vec::new(),
    };
    run_install(&root, &res, &reg, &VerifyMode::Locked(hashes))?;
    audit::warn_advisories(&root, &res, &reg);
    Ok(())
}

fn run_install(
    root: &Manifest,
    res: &resolver::Resolution,
    reg: &Registry,
    mode: &VerifyMode,
) -> anyhow::Result<()> {
    let start = Instant::now();
    let summary = installer::install_pipeline(reg, &res.packages, &res.edges, mode)?;

    installer::print_tree(&root.name, &root.version, &res.packages, &res.edges);
    Lockfile::from_resolution_with_hashes(res, &summary.hashes).save(Path::new(LOCKFILE))?;
    println!("pincer {} wrote {LOCKFILE}", "✔".green());
    println!(
        "pincer {} {} added, {} removed, {} unchanged ({}) in {:.2}s",
        "✔".green(),
        summary.added,
        summary.removed,
        summary.unchanged,
        installer::human_size(summary.bytes),
        start.elapsed().as_secs_f64()
    );
    Ok(())
}

fn why(target: &str) -> anyhow::Result<()> {
    let (root, res, _) = resolve_project()?;
    if !res.errors.is_empty() {
        fail(&res.errors);
    }

    let mut chains = Vec::new();
    let mut path = vec![root.name.clone()];
    find_paths(&root.name, target, &res.edges, &mut path, &mut chains);

    if chains.is_empty() {
        if res.packages.contains_key(target) || root.name == target {
            anyhow::bail!("no dependency chain from {} pulls in {target}", root.name);
        }
        anyhow::bail!("package '{target}' is not in the dependency graph");
    }

    println!("pincer {} {} chain(s) pull in {target}", "✔".green(), chains.len());
    for chain in &chains {
        let parts: Vec<String> = chain
            .iter()
            .enumerate()
            .map(|(i, name)| {
                let ver = if i == 0 {
                    Some(root.version.clone())
                } else {
                    res.packages.get(name).map(|v| v.to_string())
                };
                match ver {
                    Some(v) => format!("{name}@{v}"),
                    None => name.clone(),
                }
            })
            .collect();
        println!("  {}", parts.join(" -> "));
    }
    Ok(())
}

/// Same chain search and formatting used by `why`, reused by `audit`.
fn advisory_chains(
    root: &Manifest,
    res: &resolver::Resolution,
    target: &str,
) -> Vec<String> {
    let mut chains = Vec::new();
    let mut path = vec![root.name.clone()];
    find_paths(&root.name, target, &res.edges, &mut path, &mut chains);
    chains
        .iter()
        .map(|chain| {
            chain
                .iter()
                .enumerate()
                .map(|(i, name)| {
                    let ver = if i == 0 {
                        Some(root.version.clone())
                    } else {
                        res.packages.get(name).map(|v| v.to_string())
                    };
                    match ver {
                        Some(v) => format!("{name}@{v}"),
                        None => name.clone(),
                    }
                })
                .collect::<Vec<String>>()
                .join(" -> ")
        })
        .collect()
}

fn find_paths(
    node: &str,
    target: &str,
    edges: &BTreeMap<String, Vec<String>>,
    path: &mut Vec<String>,
    out: &mut Vec<Vec<String>>,
) {
    if node == target {
        out.push(path.clone());
        return;
    }
    if let Some(deps) = edges.get(node) {
        for dep in deps {
            if path.contains(dep) {
                continue;
            }
            path.push(dep.clone());
            find_paths(dep, target, edges, path, out);
            path.pop();
        }
    }
}

fn load_project_manifest() -> anyhow::Result<Manifest> {
    let path = Path::new(MANIFEST);
    if !path.exists() {
        anyhow::bail!("{MANIFEST} not found; run `pincer init` to create one");
    }
    load_manifest(path)
}

fn write_manifest(manifest: &Manifest) -> anyhow::Result<()> {
    let mut raw = serde_json::to_string_pretty(manifest)?;
    raw.push('\n');
    fs::write(MANIFEST, raw).with_context(|| format!("failed to write {MANIFEST}"))
}

fn resolve_project() -> anyhow::Result<(Manifest, resolver::Resolution, Registry)> {
    let root = load_project_manifest()?;
    let reg = load_registry_from_env()?;
    let res = resolver::resolve(&root, &reg);
    Ok((root, res, reg))
}

fn load_registry_from_env() -> anyhow::Result<Registry> {
    let loc = registry_location();
    load_registry_source(&loc).with_context(|| {
        format!(
            "failed to load registry from {loc} (set PINCER_REGISTRY to a registry directory or http(s) URL)"
        )
    })
}

fn registry_location() -> String {
    env::var("PINCER_REGISTRY").unwrap_or_else(|_| "../../registry".to_string())
}

fn fail(errors: &[resolver::ResolveError]) -> ! {
    for err in errors {
        eprintln!("{err}");
    }
    eprintln!("pincer {} {} problem(s) found", "✘".red(), errors.len());
    std::process::exit(1);
}
