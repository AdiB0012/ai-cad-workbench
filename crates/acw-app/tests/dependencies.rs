//! What the app is built from (NF-14, NF-16, NF-17, NF-25): every locked
//! package is pinned by its hash, no package reports on the user or updates
//! the app, only `acw-net` opens connections to other computers (AD-08), and
//! the app's license is named and shipped (AD-24).

// Test helpers sit outside #[test] functions, where clippy.toml allows unwrap.
#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use serde_json::Value;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(path: &str) -> String {
    std::fs::read_to_string(root().join(path)).unwrap()
}

fn toml(path: &str) -> toml::Table {
    read(path).parse().unwrap()
}

/// The `[[package]]` entries of a lock file.
fn packages(lock: &toml::Table) -> &Vec<toml::Value> {
    lock["package"].as_array().unwrap()
}

fn name(package: &toml::Value) -> &str {
    package["name"].as_str().unwrap()
}

fn sha256(text: &str) -> bool {
    text.strip_prefix("sha256:")
        .unwrap_or(text)
        .chars()
        .filter(char::is_ascii_hexdigit)
        .count()
        == 64
}

// ---------------------------------------------------------------------------
// NF-14: locked with hashes

/// `Cargo.lock`: a crate from a registry carries its checksum, a crate from
/// git its commit, and nothing else comes from outside the workspace.
#[test]
fn every_rust_crate_is_pinned_by_its_hash() {
    let lock = toml("Cargo.lock");
    let mut bare = Vec::new();
    for package in packages(&lock) {
        let Some(source) = package.get("source").and_then(|s| s.as_str()) else {
            continue; // a crate of this workspace
        };
        let pinned = if source.starts_with("registry+") {
            package
                .get("checksum")
                .and_then(|c| c.as_str())
                .is_some_and(sha256)
        } else if let Some((_, commit)) = source.split_once('#') {
            source.starts_with("git+") && commit.len() == 40
        } else {
            false
        };
        if !pinned {
            bare.push(format!("{} from {source}", name(package)));
        }
    }
    assert!(bare.is_empty(), "crates without a hash: {bare:#?}");
}

/// `workers/uv.lock`: every file a package can install from has its
/// SHA-256, and every package comes from the registry.
#[test]
fn every_python_package_is_pinned_by_its_hash() {
    let lock = toml("workers/uv.lock");
    let mut bare = Vec::new();
    for package in packages(&lock) {
        let source = package["source"].as_table().unwrap();
        if source.contains_key("virtual") {
            continue; // the worker itself
        }
        assert!(
            source.contains_key("registry"),
            "{}: {source}",
            name(package)
        );
        let sdist = package.get("sdist").map(|s| vec![s.clone()]);
        let wheels = package.get("wheels").and_then(|w| w.as_array()).cloned();
        let files: Vec<toml::Value> = sdist
            .into_iter()
            .flatten()
            .chain(wheels.into_iter().flatten())
            .collect();
        if files.is_empty()
            || !files
                .iter()
                .all(|f| f.get("hash").and_then(|h| h.as_str()).is_some_and(sha256))
        {
            bare.push(name(package).to_string());
        }
    }
    assert!(bare.is_empty(), "packages without hashes: {bare:?}");
}

/// The build tool CI installs, and the Python archives the installer
/// ships, are pinned by their SHA-256 too.
#[test]
fn the_build_tool_and_the_bundled_python_are_pinned_by_hash() {
    let tools = read("workers/build-tools.txt");
    let mut requirement: Option<(String, usize)> = None;
    let mut seen = Vec::new();
    for line in tools.lines().map(str::trim) {
        if line.starts_with('#') || line.is_empty() {
            continue;
        }
        if let Some(hash) = line.strip_prefix("--hash=") {
            let (_, hashes) = requirement.as_mut().unwrap();
            assert!(sha256(hash.trim_end_matches('\\').trim()), "{line}");
            *hashes += 1;
            continue;
        }
        seen.extend(requirement.take());
        let pin = line.trim_end_matches('\\').trim();
        assert!(pin.contains("=="), "{pin} is not pinned to one version");
        requirement = Some((pin.to_string(), 0));
    }
    seen.extend(requirement);
    assert!(!seen.is_empty());
    for (pin, hashes) in seen {
        assert!(hashes > 0, "{pin} has no hash");
    }

    let runtime = toml("workers/runtime.toml");
    let targets = runtime["python"]["targets"].as_table().unwrap();
    assert!(!targets.is_empty());
    for (target, archive) in targets {
        let hash = archive["sha256"].as_str().unwrap();
        assert!(sha256(hash), "{target}: {hash}");
    }
}

/// `ui/package-lock.json`: every package the UI installs has its SHA-512.
#[test]
fn every_npm_package_is_pinned_by_its_hash() {
    let lock: Value = serde_json::from_str(&read("ui/package-lock.json")).unwrap();
    let packages = lock["packages"].as_object().unwrap();
    let mut bare = Vec::new();
    for (path, package) in packages {
        if path.is_empty() || package["link"] == true {
            continue; // the UI itself, or a folder of it
        }
        let integrity = package["integrity"].as_str().unwrap_or_default();
        if !integrity.starts_with("sha512-") {
            bare.push(path.clone());
        }
    }
    assert!(packages.len() > 10);
    assert!(bare.is_empty(), "packages without a SHA-512: {bare:#?}");
}

// ---------------------------------------------------------------------------
// NF-16: no telemetry, no updater

/// Names, or name prefixes ending in `*`, of packages that send usage data
/// or crash reports, or update the app. Crash reports are opt-in (NF-16):
/// a reporter needs the owner's go-ahead and a switch that starts off.
const REPORTERS: [&str; 33] = [
    // Rust
    "sentry*",
    "opentelemetry*",
    "tauri-plugin-updater",
    "tauri-plugin-aptabase",
    "aptabase*",
    "posthog*",
    "mixpanel*",
    "datadog*",
    "bugsnag*",
    "rollbar*",
    "crashpad*",
    "breakpad*",
    "minidumper*",
    "self_update",
    "self-replace",
    // npm
    "@sentry/*",
    "@tauri-apps/plugin-updater",
    "@aptabase/*",
    "@segment/*",
    "@amplitude/*",
    "amplitude-js",
    "@vercel/analytics",
    "@vercel/speed-insights",
    "@datadog/*",
    "@bugsnag/*",
    "logrocket*",
    "plausible-tracker",
    "react-ga*",
    "@google-analytics/*",
    // Python
    "sentry-sdk",
    "segment-analytics-python",
    "analytics-python",
    "scarf-sdk",
];

fn reporter(package: &str) -> bool {
    let package = package.to_ascii_lowercase();
    REPORTERS.iter().any(|r| match r.strip_suffix('*') {
        Some(prefix) => package.starts_with(prefix),
        None => package == *r,
    })
}

/// No locked package, Rust, Python or npm, is one that reports on the user
/// or updates the app.
#[test]
fn no_package_reports_on_the_user_or_updates_the_app() {
    let mut names: Vec<String> = Vec::new();
    for lock in ["Cargo.lock", "workers/uv.lock"] {
        names.extend(packages(&toml(lock)).iter().map(|p| name(p).to_string()));
    }
    let npm: Value = serde_json::from_str(&read("ui/package-lock.json")).unwrap();
    for path in npm["packages"].as_object().unwrap().keys() {
        if let Some((_, package)) = path.rsplit_once("node_modules/") {
            names.push(package.to_string());
        }
    }
    assert!(names.len() > 500, "{} packages", names.len());
    let found: Vec<&String> = names.iter().filter(|n| reporter(n)).collect();
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn the_deny_list_knows_a_reporter() {
    for name in [
        "sentry",
        "sentry-core",
        "@sentry/svelte",
        "Sentry-SDK",
        "posthog-js",
    ] {
        assert!(reporter(name), "{name}");
    }
    for name in ["serde", "sent", "@sveltejs/kit", "three", "build123d"] {
        assert!(!reporter(name), "{name}");
    }
}

// ---------------------------------------------------------------------------
// NF-17: only acw-net connects out (AD-08)

/// Crates that connect to other computers. Only `acw-net` may depend on
/// one, so local-only mode and the connection log cover every connection.
const CLIENTS: [&str; 20] = [
    "reqwest",
    "ureq",
    "isahc",
    "curl",
    "attohttpc",
    "surf",
    "awc",
    "minreq",
    "rumqttc",
    "paho-mqtt",
    "suppaftp",
    "ftp",
    "async-ftp",
    "tungstenite",
    "tokio-tungstenite",
    "async-tungstenite",
    "quinn",
    "lettre",
    "hickory-resolver",
    "trust-dns-resolver",
];

/// The normal dependencies of a crate's manifest, all targets alike: name
/// and table (or version text).
fn dependencies(manifest: &toml::Table) -> Vec<(String, toml::Value)> {
    let mut found = Vec::new();
    let mut tables = vec![manifest.get("dependencies").cloned()];
    if let Some(targets) = manifest.get("target").and_then(|t| t.as_table()) {
        tables.extend(targets.values().map(|t| t.get("dependencies").cloned()));
    }
    for table in tables.into_iter().flatten() {
        for (name, spec) in table.as_table().unwrap() {
            let package = spec.get("package").and_then(|p| p.as_str()).unwrap_or(name);
            found.push((package.to_string(), spec.clone()));
        }
    }
    found
}

fn crates() -> Vec<(String, toml::Table)> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(root().join("crates")).unwrap() {
        let path = entry.unwrap().path().join("Cargo.toml");
        if let Ok(text) = std::fs::read_to_string(&path) {
            let manifest: toml::Table = text.parse().unwrap();
            let name = manifest["package"]["name"].as_str().unwrap().to_string();
            found.push((name, manifest));
        }
    }
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found
}

/// No crate but `acw-net` depends on a network client; `acw-mcp`'s HTTP
/// crate serves only, on this computer (NF-15).
#[test]
fn only_acw_net_depends_on_a_network_client() {
    let crates = crates();
    assert!(crates.iter().any(|(name, _)| name == "acw-net"));
    for (name, manifest) in &crates {
        for (dependency, spec) in dependencies(manifest) {
            if name != "acw-net" {
                assert!(
                    !CLIENTS.contains(&dependency.as_str()),
                    "{name} depends on {dependency}: connections go through acw-net (AD-08)"
                );
            }
            if dependency == "hyper" || dependency == "hyper-util" {
                let features: Vec<&str> = spec
                    .get("features")
                    .and_then(|f| f.as_array())
                    .map(|f| f.iter().filter_map(|f| f.as_str()).collect())
                    .unwrap_or_default();
                assert!(
                    name == "acw-net" || !features.iter().any(|f| f.contains("client")),
                    "{name} uses {dependency} as a client: {features:?}"
                );
            }
        }
    }
}

/// Calls that open a connection or a socket of their own.
const SOCKETS: [&str; 5] = [
    "TcpStream::connect",
    "UdpSocket::bind",
    "TcpSocket::new",
    "socket2::",
    "UnixStream::connect",
];

/// Test programs that sit in `src/bin`, outside `tests/`: they connect to a
/// server the test started on this computer.
const TEST_PROGRAMS: [&str; 1] = ["crates/acw-gateway/src/bin/fake_claude_code.rs"];

fn rust_files(dir: &Path, files: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_files(&path, files);
        } else if path.extension().is_some_and(|e| e == "rs") {
            files.push(path);
        }
    }
}

/// No source of the app but `acw-net`'s opens a socket of its own. The MCP
/// server listens on this computer only and connects nowhere.
#[test]
fn only_acw_net_opens_a_connection() {
    let root = root();
    let mut files = Vec::new();
    for (name, _) in crates() {
        if name != "acw-net" {
            rust_files(&root.join("crates").join(&name).join("src"), &mut files);
        }
    }
    assert!(files.len() > 50, "{} files", files.len());
    for file in files {
        let relative = file.strip_prefix(&root).unwrap();
        let relative = relative.to_string_lossy().replace('\\', "/");
        if TEST_PROGRAMS.contains(&relative.as_str()) {
            continue;
        }
        let text = std::fs::read_to_string(&file).unwrap();
        for call in SOCKETS {
            assert!(!text.contains(call), "{relative} calls {call}");
        }
        if text.contains("TcpListener::bind") {
            assert!(
                text.contains("TcpListener::bind((Ipv4Addr::LOCALHOST"),
                "{relative} listens beyond this computer"
            );
        }
    }
}

/// Modules of Python's standard library and packages that talk to other
/// computers. The geometry worker imports none: it reads JSON-RPC on its
/// standard input and writes only into the project's cache (AD-07).
const PYTHON_NETWORK: [&str; 12] = [
    "socket",
    "ssl",
    "urllib",
    "http",
    "ftplib",
    "smtplib",
    "xmlrpc",
    "requests",
    "httpx",
    "aiohttp",
    "urllib3",
    "websocket",
];

fn python_files(dir: &Path, files: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            python_files(&path, files);
        } else if path.extension().is_some_and(|e| e == "py") {
            files.push(path);
        }
    }
}

/// The top-level modules a line of Python imports: every item of
/// `import a, b.c as d`, or the module of `from a.b import c`.
fn imported_modules(line: &str) -> Vec<&str> {
    fn top(item: &str) -> &str {
        item.trim().split(['.', ' ']).next().unwrap_or_default()
    }
    if let Some(rest) = line.strip_prefix("import ") {
        let rest = rest.split('#').next().unwrap_or_default();
        rest.split(',').map(top).filter(|m| !m.is_empty()).collect()
    } else if let Some(rest) = line.strip_prefix("from ") {
        vec![top(rest)]
    } else {
        Vec::new()
    }
}

#[test]
fn imports_are_read_item_by_item() {
    assert_eq!(imported_modules("import os, socket"), ["os", "socket"]);
    assert_eq!(
        imported_modules("import urllib.request as r  # why"),
        ["urllib"]
    );
    assert_eq!(
        imported_modules("from http.client import HTTPConnection"),
        ["http"]
    );
    assert_eq!(imported_modules("x = 1"), Vec::<&str>::new());
}

#[test]
fn the_geometry_worker_imports_no_network_module() {
    let mut files = Vec::new();
    python_files(&root().join("workers/acw_geometry"), &mut files);
    assert!(!files.is_empty());
    for file in files {
        let text = std::fs::read_to_string(&file).unwrap();
        for line in text.lines().map(str::trim_start) {
            for module in imported_modules(line) {
                assert!(
                    !PYTHON_NETWORK.contains(&module),
                    "{} imports {module}",
                    file.display()
                );
            }
        }
    }
}

// ---------------------------------------------------------------------------
// NF-25: the app's own license

/// `LICENSE` holds the Commons Clause and Apache 2.0, every crate names it,
/// and every installer carries it, `NOTICE` and the texts `NOTICE` names
/// (AD-24).
#[test]
fn every_crate_and_installer_names_the_license() {
    let license = read("LICENSE");
    let clause = license.find("“Commons Clause” License Condition v1.0");
    let apache = license.find("Version 2.0, January 2004");
    assert!(clause.is_some() && apache.is_some(), "LICENSE lacks a text");

    let workspace = toml("Cargo.toml");
    assert_eq!(
        workspace["workspace"]["package"]["license-file"].as_str(),
        Some("LICENSE")
    );
    for (name, manifest) in crates() {
        let inherited = manifest["package"]
            .get("license-file")
            .and_then(|l| l.get("workspace"))
            .and_then(toml::Value::as_bool);
        assert_eq!(inherited, Some(true), "{name} names no license file");
    }

    let config: Value = serde_json::from_str(&read("crates/acw-app/tauri.conf.json")).unwrap();
    let shipped = [
        "LICENSE",
        "NOTICE",
        "licenses/",
        // F-312: the tasks a model is tested with, and what they take.
        "eval/needs.json",
        "eval/tasks/",
        "eval/setup/",
        "eval/files/",
        "eval/library/",
    ];
    for path in shipped {
        assert!(root().join(path).exists(), "{path} is missing");
        assert_eq!(
            config["bundle"]["resources"][format!("../../{path}")],
            path,
            "the installers lack {path}"
        );
    }
    let notice = read("NOTICE");
    for entry in std::fs::read_dir(root().join("licenses")).unwrap() {
        let file = entry.unwrap().file_name().into_string().unwrap();
        assert!(
            notice.contains(&format!("licenses/{file}")),
            "NOTICE does not name licenses/{file}"
        );
    }
}
