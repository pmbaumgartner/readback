//! Sign the independent terminal binary or the Desktop app, then archive it.
use crate::{Build, Product, copy, run_command, write};
use anyhow::Result;
use readback_backend::profile;
use std::{path::Path, process::Command};

pub(crate) const TARGET: &str = "aarch64-apple-darwin";
pub(crate) const PLATFORM: &str = "macos-arm64";
pub(crate) const BUILD_ARGS: &[&str] = &[];
const MINIMUM_MACOS: &str = "14.0";

pub(crate) fn finish(build: &Build<'_>, package: &Path) -> Result<()> {
    let code = if build.product == Product::Desktop {
        copy(
            &build.root.join("packages/bundle/icon.icns"),
            &package.join("Contents/Resources/icon.icns"),
        )?;
        let mut plist = Vec::new();
        info_plist(build.profile, &build.version).to_writer_xml(&mut plist)?;
        write(&package.join("Contents/Info.plist"), plist)?;
        package.to_owned()
    } else {
        package.join(build.product.executable())
    };
    run_command(
        Command::new("/usr/bin/codesign")
            .args(["--force", "--sign", "-"])
            .arg(code),
    )?;
    if build.archives {
        let zip = build.out.join(format!("{}.zip", build.stem()));
        crate::replace(&zip)?;
        run_command(
            Command::new("/usr/bin/ditto")
                .args(["-c", "-k", "--keepParent"])
                .arg(package)
                .arg(&zip),
        )?;
    }
    Ok(())
}

fn info_plist(profile: profile::Kind, version: &str) -> plist::Value {
    let name = profile.name();
    let display_name = format!("{name} Desktop");
    let entries = [
        ("CFBundleIdentifier", profile.identifier()),
        ("CFBundleName", name),
        ("CFBundleDisplayName", display_name.as_str()),
        ("CFBundleExecutable", name),
        ("CFBundleIconFile", "icon.icns"),
        ("CFBundlePackageType", "APPL"),
        ("CFBundleShortVersionString", version),
        ("CFBundleVersion", version),
        ("CFBundleInfoDictionaryVersion", "6.0"),
        ("LSMinimumSystemVersion", MINIMUM_MACOS),
        (
            "LSApplicationCategoryType",
            "public.app-category.productivity",
        ),
    ];
    let mut dict: plist::Dictionary = entries
        .into_iter()
        .map(|(k, v)| (k.to_owned(), plist::Value::from(v)))
        .collect();
    dict.insert("NSHighResolutionCapable".into(), true.into());
    // Finder's Open With, a drop on the Dock icon and, once the reviewer chooses Readback,
    // double-clicks open Markdown here. Alternate leaves the default app as it is.
    let markdown: plist::Dictionary = [
        ("CFBundleTypeName", plist::Value::from("Markdown document")),
        ("CFBundleTypeRole", "Editor".into()),
        ("LSHandlerRank", "Alternate".into()),
        (
            "LSItemContentTypes",
            plist::Value::Array(vec!["net.daringfireball.markdown".into()]),
        ),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v))
    .collect();
    dict.insert(
        "CFBundleDocumentTypes".into(),
        plist::Value::Array(vec![markdown.into()]),
    );
    plist::Value::Dictionary(dict)
}
