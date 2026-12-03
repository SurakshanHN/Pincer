mod installer;
mod lockfile;
mod registry;
mod resolver;

use clap::{Parser, Subcommand};
use colored::Colorize;
use lockfile::Lockfile;
use registry::{load_manifest, load_registry, Manifest};
use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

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
            let (_, res) = resolve_project()?;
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
            let (root, res) = resolve_project()?;
            if !res.errors.is_empty() {
                fail(&res.errors);
            }
            installer::print_tree(&root.name, &root.version, &res.packages, &res.edges);
            Ok(())
        }
        Command::Why { pkg } => why(&pkg),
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
    let mut raw = serde_json::to_string_pretty(&manifest)?;
    raw.push('\n');
    fs::write(path, raw)?;
    println!("pincer {} created {MANIFEST} for {name}", "✔".green());
    Ok(())
}

fn install_fresh() -> anyhow::Result<()> {
    let (root, res) = resolve_project()?;
    if !res.errors.is_empty() {
        fail(&res.errors);
    }

    for (name, ver) in &res.packages {
        let deps = res.edges.get(name).cloned().unwrap_or_default();
        installer::install_one(name, &ver.to_string(), &deps)?;
    }
    Lockfile::from_resolution(&res).save(Path::new(LOCKFILE))?;

    installer::print_tree(&root.name, &root.version, &res.packages, &res.edges);
    println!("pincer {} wrote {LOCKFILE}", "✔".green());
    println!("pincer {} Installed {} packages", "✔".green(), res.packages.len());
    Ok(())
}

fn install_frozen() -> anyhow::Result<()> {
    let root = load_manifest(Path::new(MANIFEST))?;
    let lock = lockfile::load(Path::new(LOCKFILE))?;
    let packages = lock.versions()?;

    let mut edges = lock.edges();
    let root_deps = root
        .dependencies
        .keys()
        .filter(|d| lock.packages.contains_key(*d))
        .cloned()
        .collect();
    edges.insert(root.name.clone(), root_deps);

    for (name, pkg) in &lock.packages {
        installer::install_one(name, &pkg.version, &pkg.dependencies)?;
    }

    installer::print_tree(&root.name, &root.version, &packages, &edges);
    println!("pincer {} Installed {} packages (frozen)", "✔".green(), lock.packages.len());
    Ok(())
}

fn why(target: &str) -> anyhow::Result<()> {
    let (root, res) = resolve_project()?;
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

fn resolve_project() -> anyhow::Result<(Manifest, resolver::Resolution)> {
    let root = load_manifest(Path::new(MANIFEST))?;
    let reg = load_registry(&registry_dir())?;
    let res = resolver::resolve(&root, &reg);
    Ok((root, res))
}

fn registry_dir() -> PathBuf {
    env::var_os("PINCER_REGISTRY")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("../../registry"))
}

fn fail(errors: &[resolver::ResolveError]) -> ! {
    for err in errors {
        eprintln!("{err}");
    }
    eprintln!("pincer {} {} problem(s) found", "✘".red(), errors.len());
    std::process::exit(1);
}
