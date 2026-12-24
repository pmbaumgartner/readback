//! Which installation this command runs from, and the profile it uses. Finding either
//! never needs Readback Desktop.
use anyhow::Result;
use readback_backend::profile::{self, Package};
use std::path::PathBuf;

/// This CLI's resolved executable and the package it belongs to, if any.
pub(crate) fn locate() -> Result<(PathBuf, Option<Package>)> {
    let exe = profile::current_exe()?;
    let package = Package::of_cli(&exe)?;
    Ok((exe, package))
}

pub(crate) fn user_profile(package: Option<&Package>) -> Result<profile::Profile> {
    profile::Profile::new(package.map_or(profile::Kind::Production, |p| p.kind))
}

pub(crate) fn current_profile() -> Result<profile::Profile> {
    user_profile(locate()?.1.as_ref())
}
