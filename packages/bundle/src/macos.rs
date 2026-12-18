//! The macOS app: `<name>.app` with the CLI at `Contents/Resources/bin/readback`,
//! ad-hoc signed.
use crate::{Build, Layout, copy, run_command, write};
use anyhow::{Context, Result};
use readback_backend::profile::{self, PACKAGED_CLI, RESOURCES};
use std::{path::Path, process::Command};

pub(crate) const TARGET: &str = "aarch64-apple-darwin";
pub(crate) const BUILD_ARGS: &[&str] = &[];
const MINIMUM_MACOS: &str = "14.0";

/// The `.app`, with the app as its executable.
pub(crate) fn layout(profile: profile::Kind) -> Layout {
    Layout {
        name: format!("{}.app", profile.name()),
        app: format!("Contents/MacOS/{}", profile.name()),
        notices: format!("{RESOURCES}/notices"),
    }
}

/// Add the icon and `Info.plist`, sign the bundle, and zip it when asked.
pub(crate) fn finish(build: &Build<'_>, app: &Path) -> Result<()> {
    let profile = build.profile;
    copy(
        &build.root.join("packages/bundle/icon.icns"),
        &app.join(RESOURCES).join("icon.icns"),
    )?;
    let mut plist = Vec::new();
    info_plist(profile)
        .to_writer_xml(&mut plist)
        .context("Cannot write Info.plist")?;
    write(&app.join("Contents/Info.plist"), plist)?;
    // Nested code first, then the bundle that seals it.
    for code in [app.join(PACKAGED_CLI), app.to_owned()] {
        run_command(
            Command::new("/usr/bin/codesign")
                .args(["--force", "--sign", "-"])
                .arg(code),
        )?;
    }
    if build.archives {
        let zip = build.out.join(format!(
            "{}-{}-macos-arm64.zip",
            profile.slug(),
            env!("CARGO_PKG_VERSION")
        ));
        crate::replace(&zip)?;
        run_command(
            Command::new("/usr/bin/ditto")
                .args(["-c", "-k", "--keepParent"])
                .arg(app)
                .arg(&zip),
        )?;
    }
    Ok(())
}

fn info_plist(profile: profile::Kind) -> plist::Value {
    let version = env!("CARGO_PKG_VERSION");
    let name = profile.name();
    let entries = [
        ("CFBundleIdentifier", profile.identifier()),
        ("CFBundleName", name),
        ("CFBundleDisplayName", name),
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
