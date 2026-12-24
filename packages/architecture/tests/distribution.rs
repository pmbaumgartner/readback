//! A Terminal release builds both the command and the packaging tool. Even
//! unused, renamed or transitive Cargo dependencies can require a GUI toolchain.
use std::{collections::BTreeSet, process::Command};

const DESKTOP_ONLY: &[&str] = &[
    "readback-gui",
    "readback-pele",
    "rquickjs",
    "rquickjs-core",
    "rquickjs-sys",
    "eframe",
    "egui",
    "wgpu",
    "winit",
    "rfd",
    "wayland-client",
    "x11",
    "x11-dl",
    "x11rb",
    "objc2-app-kit",
];

#[test]
fn terminal_builds_without_desktop_dependencies() {
    // Cargo evaluates build dependencies for the host even with --target.
    // Include all platform branches so Linux CI also sees Mac build tools.
    for root in ["readback-cli", "readback-bundle"] {
        let output = Command::new(env!("CARGO"))
            .args(["tree", "--locked", "-p", root, "--target", "all"])
            .args([
                "--edges",
                "normal,build",
                "--prefix",
                "depth",
                "--format",
                " {p}",
            ])
            .output()
            .expect("run cargo tree");
        assert!(
            output.status.success(),
            "cannot resolve {root}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        // Each row starts with the depth and the resolved package name.
        let tree = String::from_utf8(output.stdout).unwrap();
        let mut path = Vec::new();
        for row in tree.lines() {
            let mut fields = row.split_whitespace();
            let depth: usize = fields.next().unwrap().parse().expect("dependency depth");
            let name = fields.next().expect("package name");
            assert!(depth <= path.len(), "missing parent in {row}");
            path.truncate(depth);
            path.push(name);
            assert!(
                !DESKTOP_ONLY.contains(&name),
                "Terminal must build without Desktop: {}. Keep windowing and Pele in readback-gui.",
                path.join(" -> ")
            );
        }
        assert!(
            path.len() > 1 && path[0] == root,
            "missing dependency tree for {root}"
        );
    }
}

/// The first diagram in the guide is the list of allowed dependencies between our crates.
#[test]
fn crate_dependencies_match_the_guide() {
    let guide = include_str!("../../../docs/architecture.md");
    let diagram = guide
        .split_once("```mermaid\nflowchart TD\n")
        .and_then(|(_, rest)| rest.split_once("```"))
        .expect("the crate diagram in docs/architecture.md")
        .0;
    let documented: BTreeSet<(String, String)> = diagram
        .lines()
        .map(|line| {
            let (from, to) = line.split_once("-->").expect("one arrow on each line");
            let package = |name: &str| format!("readback-{}", name.trim().to_lowercase());
            (package(from), package(to))
        })
        .collect();

    let output = Command::new(env!("CARGO"))
        .args(["tree", "--locked", "--workspace", "--target", "all"])
        .args(["--edges", "normal,build", "--depth", "1"])
        .args(["--prefix", "depth", "--format", " {p}"])
        .output()
        .expect("run cargo tree");
    assert!(
        output.status.success(),
        "cannot resolve the workspace: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let tree = String::from_utf8(output.stdout).unwrap();
    let mut actual = BTreeSet::new();
    let mut root = "";
    for row in tree.lines().filter(|row| !row.is_empty()) {
        let mut fields = row.split_whitespace();
        let depth = fields.next().unwrap();
        let name = fields.next().expect("package name");
        if depth == "0" {
            root = name;
        } else if name.starts_with("readback-") {
            actual.insert((root.to_owned(), name.to_owned()));
        }
    }
    let undocumented: Vec<_> = actual.difference(&documented).collect();
    let stale: Vec<_> = documented.difference(&actual).collect();
    assert!(
        undocumented.is_empty() && stale.is_empty(),
        "The crate diagram in docs/architecture.md is out of date. \
         Missing arrows: {undocumented:?}. Arrows without a dependency: {stale:?}. \
         Add an arrow only for a deliberate new dependency."
    );
}
