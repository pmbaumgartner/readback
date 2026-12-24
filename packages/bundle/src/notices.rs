//! License notices for what the app ships: Readback's own license, the vendored fonts,
//! icons, dictionary and Pele, and every crate linked into the app or the CLI. A crate whose
//! sources lack its full license text needs a pinned override with a checksum.
use crate::{Build, Product, copy, copy_dir, walk, write};
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashSet},
    path::Path,
    process::Command,
};

const OVERRIDES: &str = "packages/bundle/license-overrides";
#[derive(Deserialize)]
struct CargoMetadata {
    packages: Vec<CargoPackage>,
}

#[derive(Deserialize)]
struct CargoPackage {
    name: String,
    version: String,
    source: Option<String>,
    license: Option<String>,
    license_file: Option<String>,
    manifest_path: String,
}

#[derive(Deserialize)]
struct Provenance {
    packages: BTreeMap<String, OverrideEntry>,
    sources: BTreeMap<String, SourceEntry>,
}

#[derive(Clone, Deserialize, Serialize)]
struct OverrideEntry {
    repository: String,
    commit: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    path_in_vcs: Option<String>,
    license: String,
    files: Vec<String>,
}

#[derive(Clone, Deserialize, Serialize)]
struct SourceEntry {
    url: String,
    sha256: String,
}

#[derive(Serialize)]
struct OverrideRecord<'a> {
    package: &'a OverrideEntry,
    sources: BTreeMap<&'a str, &'a SourceEntry>,
}

/// Every notice for what the package ships, in `dest`.
pub(crate) fn assemble(build: &Build<'_>, target: &str, dest: &Path) -> Result<()> {
    let root = build.root;
    copy(&root.join("LICENSE"), &dest.join("Readback-LICENSE"))?;
    if build.product == Product::Desktop {
        let assets = root.join("packages/gui/assets");
        for (from, to) in [
            ("fonts/OFL-CompanionMono.md", "font-companion-mono-OFL.md"),
            ("fonts/OFL-SourceSans3.md", "font-source-sans-3-OFL.md"),
            ("fonts/OFL-SourceSerif4.md", "font-source-serif-4-OFL.md"),
            (
                "fonts/OFL-AtkinsonHyperlegibleNext.md",
                "font-atkinson-hyperlegible-next-OFL.md",
            ),
            (
                "fonts/OFL-AtkinsonHyperlegibleMono.md",
                "font-atkinson-hyperlegible-mono-OFL.md",
            ),
            ("icons/LICENSE-lucide.txt", "lucide-LICENSE.txt"),
            ("dictionary/README_en_US.txt", "dictionary-en_US-README.txt"),
        ] {
            copy(&assets.join(from), &dest.join(to))?;
        }
        copy(
            &root.join("packages/pele/LICENSE"),
            &dest.join("pele-LICENSE.txt"),
        )?;
    }
    let provenance: Provenance = read_json(&root.join(OVERRIDES).join("provenance.json"))?;
    let missing: Vec<String> = shipped_crates(root, target, build.product)?
        .iter()
        .filter_map(|package| {
            crate_notice(root, &provenance, package, dest)
                .err()
                .map(|e| format!("{e:#}"))
        })
        .collect();
    if !missing.is_empty() {
        bail!("{}", missing.join("\n"));
    }
    Ok(())
}

/// Registry and git crates linked into the shipped binaries, with the features a release
/// build resolves (`cargo metadata` would add dev-dependency features).
fn shipped_crates(root: &Path, target: &str, product: Product) -> Result<Vec<CargoPackage>> {
    let cargo = |args: &[&str]| -> Result<Vec<u8>> {
        let output = Command::new(env!("CARGO"))
            .current_dir(root)
            .args(args)
            .output()
            .context("Cannot run cargo")?;
        if !output.status.success() {
            bail!("cargo {} failed", args[0]);
        }
        Ok(output.stdout)
    };
    let mut tree = vec!["tree", "--locked", "-e", "normal", "--target", target];
    tree.extend(["--prefix", "none", "--format", "{p}"]);
    tree.extend(["-p", crate::crate_name(product)]);
    let tree = String::from_utf8(cargo(&tree)?).context("Malformed cargo tree output")?;
    let linked: HashSet<(&str, &str)> = tree
        .lines()
        .filter(|line| !line.is_empty()) // cargo separates package roots with a blank line
        .map(|line| {
            let mut words = line.split_whitespace();
            let malformed = || format!("Malformed cargo tree line: {line}");
            let name = words.next().with_context(malformed)?;
            let version = words
                .next()
                .and_then(|v| v.strip_prefix('v'))
                .filter(|v| !v.is_empty())
                .with_context(malformed)?;
            Ok((name, version))
        })
        .collect::<Result<_>>()?;
    let metadata = cargo(&["metadata", "--locked", "--format-version", "1"])?;
    let metadata: CargoMetadata =
        serde_json::from_slice(&metadata).context("Malformed cargo metadata")?;
    let mut shipped: Vec<CargoPackage> = metadata
        .packages
        .into_iter()
        .filter(|p| p.source.is_some() && linked.contains(&(p.name.as_str(), p.version.as_str())))
        .collect();
    shipped.sort_by(|a, b| (&a.name, &a.version).cmp(&(&b.name, &b.version)));
    Ok(shipped)
}

fn crate_notice(
    root: &Path,
    provenance: &Provenance,
    package: &CargoPackage,
    dest: &Path,
) -> Result<()> {
    let (name, version) = (package.name.as_str(), package.version.as_str());
    let license = package.license.as_deref();
    let id = format!("rust-{name}-{version}");
    let dir = Path::new(&package.manifest_path)
        .parent()
        .context("Manifest without a directory")?;
    let mut files: Vec<String> = std::fs::read_dir(dir)
        .with_context(|| format!("Cannot read {}", dir.display()))?
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|f| is_license_name(f))
        .collect();
    if let Some(declared) = package.license_file.as_deref() {
        let declared = Path::new(declared).strip_prefix(dir).map_or_else(
            |_| declared.to_owned(),
            |p| p.to_string_lossy().into_owned(),
        );
        if !files.contains(&declared) {
            files.push(declared);
        }
    }
    files.sort();
    let overrides = root.join(OVERRIDES);
    let use_override = !files.iter().any(|f| contains_license(&dir.join(f)));
    // The override's record and its verified texts.
    let verified = if use_override {
        let entry = provenance.packages.get(&id).with_context(|| {
            format!("Missing full license text for {id}; add a pinned license override.")
        })?;
        if license.is_some_and(|l| l != entry.license) {
            bail!(
                "License override mismatch for {id}: expected {:?}, override has {}",
                license,
                entry.license
            );
        }
        let mut sources = BTreeMap::new();
        let mut texts = Vec::new();
        for file in &entry.files {
            let path = overrides.join(file);
            let bytes =
                std::fs::read(&path).with_context(|| format!("Cannot read {}", path.display()))?;
            let digest = format!("{:x}", Sha256::digest(&bytes));
            let source = provenance
                .sources
                .get(file)
                .filter(|source| source.sha256 == digest)
                .with_context(|| format!("License override checksum mismatch: {file}"))?;
            sources.insert(file.as_str(), source);
            texts.push((file, bytes));
        }
        if !texts
            .iter()
            .any(|(_, bytes)| has_full_text(&String::from_utf8_lossy(bytes)))
        {
            bail!("Override lacks full license text for {id}");
        }
        let record = OverrideRecord {
            package: entry,
            sources,
        };
        Some((record, texts))
    } else {
        None
    };
    let out = dest.join(id.replace(
        |c: char| !(c.is_ascii_alphanumeric() || "._-".contains(c)),
        "_",
    ));
    write(
        &out.join("metadata.txt"),
        format!(
            "{name}-{version}\nLicense: {}\n",
            license.unwrap_or("See included license files")
        ),
    )?;
    for file in &files {
        let from = dir.join(file);
        if from.is_dir() {
            copy_dir(
                &from,
                &out.join(
                    Path::new(file)
                        .file_name()
                        .context("License path has no filename")?,
                ),
            )?;
        } else {
            copy(
                &from,
                &out.join(
                    Path::new(file)
                        .file_name()
                        .context("License path has no filename")?,
                ),
            )?;
        }
    }
    if let Some((record, texts)) = verified {
        for (file, bytes) in texts {
            write(&out.join(file), bytes)?;
        }
        copy(
            &overrides.join("README.md"),
            &out.join("OVERRIDE-README.md"),
        )?;
        let json = serde_json::to_string_pretty(&record)?;
        write(&out.join("provenance.json"), format!("{json}\n"))?;
    }
    Ok(())
}

/// LICENSE, LICENCE, COPYING or NOTICE, alone or followed by a separator, or LICENSES.
fn is_license_name(file: &str) -> bool {
    let lower = file.to_ascii_lowercase();
    // LICENSES is the REUSE directory of license texts.
    lower == "licenses"
        || ["license", "licence", "copying", "notice"]
            .iter()
            .any(|stem| {
                lower
                    .strip_prefix(stem)
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with(['.', '_', '-']))
            })
}

fn contains_license(path: &Path) -> bool {
    let files = if path.is_dir() {
        walk(path)
            .unwrap_or_default()
            .into_iter()
            .filter(|(_, meta)| meta.is_file())
            .map(|(file, _)| file)
            .collect()
    } else {
        vec![path.to_owned()]
    };
    files.iter().any(|file| {
        std::fs::read(file).is_ok_and(|bytes| has_full_text(&String::from_utf8_lossy(&bytes)))
    })
}

/// Whether text carries a license's terms rather than only naming it.
fn has_full_text(text: &str) -> bool {
    let lower = text.to_lowercase();
    text.len() > 300
        && [
            "permission is hereby granted",
            "redistribution and use",
            "mozilla public license",
            "apache license",
            "permission to use, copy",
            "permission is granted to anyone",
            "general public license",
            "creative commons",
            "this is free and unencumbered software",
        ]
        .iter()
        .any(|phrase| lower.contains(phrase))
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    let bytes = std::fs::read(path).with_context(|| format!("Cannot read {}", path.display()))?;
    serde_json::from_slice(&bytes).with_context(|| format!("Malformed {}", path.display()))
}

#[test]
fn declared_parent_license_stays_in_notice_directory() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let package_dir = root.join("crate");
    std::fs::create_dir(&package_dir).unwrap();
    let text = format!(
        "Permission is hereby granted {}",
        "license terms ".repeat(40)
    );
    std::fs::write(root.join("LICENSE"), &text).unwrap();
    let package = CargoPackage {
        name: "example".into(),
        version: "1.0.0".into(),
        source: None,
        license: Some("MIT".into()),
        license_file: Some("../LICENSE".into()),
        manifest_path: package_dir
            .join("Cargo.toml")
            .to_string_lossy()
            .into_owned(),
    };
    let provenance = Provenance {
        packages: BTreeMap::new(),
        sources: BTreeMap::new(),
    };
    let dest = root.join("notices");
    crate_notice(root, &provenance, &package, &dest).unwrap();
    assert_eq!(
        std::fs::read_to_string(dest.join("rust-example-1.0.0/LICENSE")).unwrap(),
        text
    );
    assert!(!dest.join("LICENSE").exists());
}
