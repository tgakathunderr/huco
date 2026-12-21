//! Packages: a project is a folder with a `huco.toml`; its dependencies are
//! other HUCO modules, from a folder (`path`) or a git repository (`git`).
//!
//! ```toml
//! [package]
//! name = "shop"
//! version = "0.1.0"
//!
//! [dependencies]
//! geometry = { path = "../geometry" }
//! web-tools = { git = "https://example.com/web-tools.git", rev = "main" }
//! ```
//!
//! `huco fetch` clones git dependencies into `.huco/packages/NAME/` and writes
//! the commit of each to `huco.lock`, so later fetches get exactly the same code;
//! `use NAME` then finds `NAME.huco` or `main.huco` there (see `modules`).
//! Only this small part of TOML is read: sections, and `key = "text"` or
//! `key = { key = "text", … }` lines.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const MANIFEST: &str = "huco.toml";
pub const LOCK: &str = "huco.lock";

/// Where a dependency comes from.
#[derive(Clone, Debug, PartialEq)]
pub enum Dependency {
    Path(String),
    Git { url: String, rev: Option<String> },
}

/// What a `huco.toml` says.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Manifest {
    pub name: String,
    pub version: String,
    pub dependencies: BTreeMap<String, Dependency>,
}

/// The project folder a file belongs to: the nearest folder above it with a `huco.toml`.
pub fn root_of(file: &Path) -> Option<PathBuf> {
    let start = file.canonicalize().ok()?;
    start.ancestors().skip(1).find(|d| d.join(MANIFEST).is_file()).map(Path::to_path_buf)
}

/// The folder of a `path` dependency of the project at `root`, if `name` is one.
pub fn path_dependency(root: &Path, name: &str) -> Option<PathBuf> {
    let manifest = read_manifest(root).ok()?;
    match manifest.dependencies.get(name)? {
        Dependency::Path(p) => Some(root.join(p)),
        Dependency::Git { .. } => None,
    }
}

pub fn read_manifest(root: &Path) -> Result<Manifest, String> {
    let path = root.join(MANIFEST);
    let text = std::fs::read_to_string(&path).map_err(|e| format!("could not read {}: {e}", path.display()))?;
    parse_manifest(&text).map_err(|e| format!("{}: {e}", path.display()))
}

/// Reads the small part of TOML a manifest uses.
pub fn parse_manifest(text: &str) -> Result<Manifest, String> {
    let mut manifest = Manifest::default();
    let mut section = String::new();
    for (i, raw) in text.lines().enumerate() {
        let line = raw.split(" #").next().unwrap_or("").trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            section = name.trim().to_string();
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            return Err(format!("line {}: expected `key = value`", i + 1));
        };
        let (key, value) = (key.trim(), value.trim());
        match section.as_str() {
            "package" => match key {
                "name" => manifest.name = text_value(value, i)?,
                "version" => manifest.version = text_value(value, i)?,
                _ => {}
            },
            "dependencies" => {
                check_name(key).map_err(|e| format!("line {}: {e}", i + 1))?;
                manifest.dependencies.insert(key.to_string(), dependency(value, i)?);
            }
            _ => {}
        }
    }
    Ok(manifest)
}

fn text_value(value: &str, line: usize) -> Result<String, String> {
    value.strip_prefix('"').and_then(|v| v.strip_suffix('"')).map(str::to_string).ok_or_else(|| format!("line {}: expected text in quotes", line + 1))
}

fn dependency(value: &str, line: usize) -> Result<Dependency, String> {
    let inner = value.strip_prefix('{').and_then(|v| v.strip_suffix('}')).ok_or_else(|| format!("line {}: expected `{{ path = \"…\" }}` or `{{ git = \"…\" }}`", line + 1))?;
    let mut fields = BTreeMap::new();
    for part in inner.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        let (k, v) = part.split_once('=').ok_or_else(|| format!("line {}: expected `key = \"value\"`", line + 1))?;
        fields.insert(k.trim().to_string(), text_value(v.trim(), line)?);
    }
    match (fields.remove("path"), fields.remove("git")) {
        (Some(path), None) => Ok(Dependency::Path(path)),
        (None, Some(url)) => Ok(Dependency::Git { url, rev: fields.remove("rev") }),
        _ => Err(format!("line {}: a dependency needs either `path` or `git`", line + 1)),
    }
}

/// Package names are module names: letters, digits, `-` and `_`.
pub fn check_name(name: &str) -> Result<(), String> {
    let ok = !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') && !name.starts_with('-');
    if ok {
        Ok(())
    } else {
        Err(format!("`{name}` can't be a package name: use letters, digits, `-` and `_`"))
    }
}

pub fn write_manifest(manifest: &Manifest) -> String {
    let mut s = format!("[package]\nname = \"{}\"\nversion = \"{}\"\n\n[dependencies]\n", manifest.name, manifest.version);
    for (name, dep) in &manifest.dependencies {
        let line = match dep {
            Dependency::Path(p) => format!("{name} = {{ path = \"{p}\" }}\n"),
            Dependency::Git { url, rev: Some(rev) } => format!("{name} = {{ git = \"{url}\", rev = \"{rev}\" }}\n"),
            Dependency::Git { url, rev: None } => format!("{name} = {{ git = \"{url}\" }}\n"),
        };
        s.push_str(&line);
    }
    s
}

/// Runs `huco new NAME`, `huco add NAME --path FOLDER | --git URL [--rev REV]`
/// or `huco fetch` in the current folder; gives what to print.
pub fn command(name: &str, args: &[String]) -> Result<Vec<String>, String> {
    let here = std::env::current_dir().map_err(|e| e.to_string())?;
    let flag = |f: &str| args.iter().position(|a| a == f).and_then(|i| args.get(i + 1)).cloned();
    let project = || here.ancestors().find(|d| d.join(MANIFEST).is_file()).map(Path::to_path_buf).ok_or_else(|| format!("there is no {MANIFEST} here or above; make a project with `huco new NAME`"));
    match name {
        "new" => {
            let name = args.first().ok_or("say what to call the project: `huco new NAME`")?;
            let dir = new_project(&here, name)?;
            Ok(vec![format!("Made {}: run it with `huco run {name}/main.huco`.", dir.display())])
        }
        "add" => {
            let package = args.first().filter(|a| !a.starts_with("--")).ok_or("say which package to add: `huco add NAME --path FOLDER`")?;
            let dependency = match (flag("--path"), flag("--git")) {
                (Some(path), None) => Dependency::Path(path.replace('\\', "/")),
                (None, Some(url)) => Dependency::Git { url, rev: flag("--rev") },
                _ => return Err("give either `--path FOLDER` or `--git URL`".into()),
            };
            add(&project()?, package, dependency)?;
            Ok(vec![format!("Added {package}. Run `huco fetch` to get it, then `use {package}`.")])
        }
        _ => fetch(&project()?),
    }
}

/// `huco new NAME`: a folder with a manifest and a program that says hello.
pub fn new_project(parent: &Path, name: &str) -> Result<PathBuf, String> {
    check_name(name)?;
    let dir = parent.join(name);
    if dir.exists() {
        return Err(format!("{} already exists", dir.display()));
    }
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let manifest = Manifest { name: name.to_string(), version: "0.1.0".into(), dependencies: BTreeMap::new() };
    std::fs::write(dir.join(MANIFEST), write_manifest(&manifest)).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("main.huco"), format!("say \"Hello from {name}!\"\n")).map_err(|e| e.to_string())?;
    std::fs::write(dir.join(".gitignore"), ".huco/\n").map_err(|e| e.to_string())?;
    Ok(dir)
}

/// `huco add NAME --path FOLDER` or `--git URL [--rev REV]`.
pub fn add(root: &Path, name: &str, dependency: Dependency) -> Result<(), String> {
    check_name(name)?;
    let values = match &dependency {
        Dependency::Path(p) => vec![p.as_str()],
        Dependency::Git { url, rev } => std::iter::once(url.as_str()).chain(rev.as_deref()).collect(),
    };
    if let Some(bad) = values.iter().find(|v| v.is_empty() || v.contains('"') || v.contains('\\') || v.chars().any(char::is_control)) {
        return Err(format!("`{bad}` can't go in {MANIFEST}: leave out quotes, backslashes and line breaks (write folders with `/`)"));
    }
    let mut manifest = read_manifest(root)?;
    manifest.dependencies.insert(name.to_string(), dependency);
    std::fs::write(root.join(MANIFEST), write_manifest(&manifest)).map_err(|e| e.to_string())
}

/// `huco fetch`: clones or updates every git dependency, at the commit in
/// `huco.lock` if there is one, and records the commits. Gives what it did.
pub fn fetch(root: &Path) -> Result<Vec<String>, String> {
    let manifest = read_manifest(root)?;
    let mut lock = read_lock(root);
    let mut done = Vec::new();
    for (name, dep) in &manifest.dependencies {
        match dep {
            Dependency::Path(p) => {
                if !root.join(p).is_dir() {
                    return Err(format!("the folder of `{name}`, {p}, does not exist"));
                }
                done.push(format!("{name}: uses the folder {p}"));
            }
            Dependency::Git { url, rev } => {
                let dir = root.join(".huco").join("packages").join(name);
                let wanted = lock.get(name).filter(|(u, _)| u == url).map(|(_, c)| c.clone()).or_else(|| rev.clone());
                let commit = clone_at(url, &dir, wanted.as_deref())?;
                done.push(format!("{name}: {url} at {}", &commit[..commit.len().min(12)]));
                lock.insert(name.clone(), (url.clone(), commit));
            }
        }
    }
    lock.retain(|name, _| matches!(manifest.dependencies.get(name), Some(Dependency::Git { .. })));
    let text: String = lock.iter().map(|(n, (u, c))| format!("{n} = {{ git = \"{u}\", commit = \"{c}\" }}\n")).collect();
    std::fs::write(root.join(LOCK), format!("# Written by `huco fetch`: the exact commit of each git dependency.\n{text}")).map_err(|e| e.to_string())?;
    Ok(done)
}

fn read_lock(root: &Path) -> BTreeMap<String, (String, String)> {
    let text = std::fs::read_to_string(root.join(LOCK)).unwrap_or_default();
    let mut lock = BTreeMap::new();
    for (i, line) in text.lines().enumerate() {
        let Some((name, value)) = line.split_once('=') else { continue };
        if let Ok(Dependency::Git { url, rev: Some(commit) }) = dependency(&value.trim().replacen("commit =", "rev =", 1), i) {
            lock.insert(name.trim().to_string(), (url, commit));
        }
    }
    lock
}

/// Clones `url` into `dir` (or fetches, if it is there), checks out `rev`, and
/// gives the commit checked out. Runs `git` directly, never through a shell.
/// Whether `url` is a git address HUCO fetches from: `https://`, `ssh://`,
/// `git://` or `user@host:path`, with no spaces or control characters.
fn is_git_address(url: &str) -> bool {
    let scp_like = url.split_once(':').is_some_and(|(host, _)| host.contains('@') && !host.contains('/'));
    let allowed = ["https://", "ssh://", "git://"].iter().any(|p| url.starts_with(p)) || scp_like;
    allowed && !url.starts_with('-') && !url.chars().any(|c| c.is_whitespace() || c.is_control())
}

fn clone_at(url: &str, dir: &Path, rev: Option<&str>) -> Result<String, String> {
    if !is_git_address(url) {
        return Err(format!("`{url}` is not a git address HUCO fetches from: use https://, ssh://, git:// or user@host:path"));
    }
    if rev.is_some_and(|r| r.starts_with('-') || r.chars().any(|c| c.is_whitespace() || c.is_control())) {
        return Err(format!("`{}` is not a branch, tag or commit", rev.unwrap_or_default()));
    }
    // A package folder that came from elsewhere (an archive of the project, say)
    // may hold a repository set up to run commands: only reuse one that HUCO
    // could have made, cloned from this address.
    if dir.join(".git").is_dir() && git(dir, &["config", "--get", "remote.origin.url"]).map(|u| u.trim().to_string()).ok().as_deref() != Some(url) {
        std::fs::remove_dir_all(dir).map_err(|e| format!("could not replace {}: {e}", dir.display()))?;
    }
    if dir.join(".git").is_dir() {
        git(dir, &["fetch", "--quiet", "origin"])?;
    } else {
        if let Some(parent) = dir.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        git(Path::new("."), &["clone", "--quiet", "--", url, &dir.display().to_string()])?;
    }
    if let Some(rev) = rev {
        let target = if git(dir, &["rev-parse", "--verify", "--quiet", &format!("origin/{rev}")]).is_ok() { format!("origin/{rev}") } else { rev.to_string() };
        git(dir, &["checkout", "--quiet", "--detach", &target])?;
    }
    git(dir, &["rev-parse", "HEAD"]).map(|s| s.trim().to_string())
}

fn git(dir: &Path, args: &[&str]) -> Result<String, String> {
    // Settings in a fetched repository must not run anything.
    let safe = ["-c", "core.fsmonitor=", "-c", "core.hooksPath=", "-c", "protocol.file.allow=never", "-c", "protocol.ext.allow=never"];
    let out = Command::new("git")
        .args(safe)
        .args(args)
        .current_dir(dir)
        .env("GIT_ALLOW_PROTOCOL", "https:ssh:git")
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .map_err(|e| format!("could not run git: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(format!("git {} failed: {}", args.first().unwrap_or(&""), String::from_utf8_lossy(&out.stderr).trim()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_network_git_addresses_are_fetched() {
        for ok in ["https://github.com/a/b.git", "ssh://git@host/x", "git://host/x", "git@github.com:a/b.git"] {
            assert!(is_git_address(ok), "{ok}");
        }
        for bad in ["--upload-pack=touch x", "file:///etc", "/home/me/repo", "../repo", "C:/repo", "ext::sh -c x", "https://a b", "https://a\nb"] {
            assert!(!is_git_address(bad), "{bad}");
        }
    }

    #[test]
    fn reads_and_writes_manifests() {
        let text = "[package]\nname = \"shop\"\nversion = \"0.1.0\"\n\n[dependencies]\ngeometry = { path = \"../geometry\" }\n\
                    tools = { git = \"https://example.com/t.git\", rev = \"v1\" } # pinned\n";
        let m = parse_manifest(text).expect("parses");
        assert_eq!(m.name, "shop");
        assert_eq!(m.dependencies["geometry"], Dependency::Path("../geometry".into()));
        assert_eq!(m.dependencies["tools"], Dependency::Git { url: "https://example.com/t.git".into(), rev: Some("v1".into()) });
        assert_eq!(parse_manifest(&write_manifest(&m)).expect("round trip"), m);
    }

    #[test]
    fn refuses_bad_manifests_and_names() {
        assert!(parse_manifest("[dependencies]\nx = { }\n").is_err());
        assert!(parse_manifest("[package]\nname = shop\n").is_err());
        assert!(check_name("../evil").is_err());
        assert!(check_name("-x").is_err());
    }

    #[test]
    fn new_project_and_path_dependency() {
        let parent = std::env::temp_dir().join(format!("huco-package-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&parent);
        std::fs::create_dir_all(parent.join("geometry")).expect("dir");
        let dir = new_project(&parent, "shop").expect("new");
        assert!(new_project(&parent, "shop").is_err());
        add(&dir, "geometry", Dependency::Path("../geometry".into())).expect("add");
        assert_eq!(path_dependency(&dir, "geometry"), Some(dir.join("../geometry")));
        assert_eq!(root_of(&dir.join("main.huco")), dir.canonicalize().ok());
        assert_eq!(fetch(&dir).expect("fetch").len(), 1);
        let _ = std::fs::remove_dir_all(&parent);
    }
}
