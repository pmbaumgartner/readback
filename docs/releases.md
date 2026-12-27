# Releasing Readback

Release Readback first. Readback Desktop is optional and has its own schedule.
Both packages use the same workspace lockfile. They embed Core and the backend
from their respective tagged commits.

| Product | Package | Changelog | Tag example |
| --- | --- | --- | --- |
| Readback | `readback-cli` | [Terminal](../packages/cli/CHANGELOG.md) | `terminal-v0.1.0` |
| Readback Desktop | `readback-gui` | [Desktop](../packages/gui/CHANGELOG.md) | `desktop-v0.1.0` |

## Run the checks locally

Run `./dev check` for the full workspace or `./dev test` for the GUI tests.
The GUI tests use system fonts to render Japanese, Arabic and emoji. On Ubuntu,
install `fonts-dejavu-core`, `fonts-noto-cjk` and `fonts-noto-color-emoji`.

## Prepare a release

1. Change the selected package’s version and refresh the lockfile with
   `cargo metadata --format-version 1 >/dev/null`. Add a matching `## X.Y.Z`
   section to that product’s changelog. The workspace version belongs to
   private libraries and tools.
2. Check the notes with `scripts/release-notes.sh terminal 0.1.0`, substituting
   the product and version. Wait for CI to pass on the exact commit on main.
3. Push the matching release tag. The workflow
   validates the version, builds clean packages on Apple silicon macOS and
   both x86_64 and ARM64 Linux, checks the downloads, and publishes the notes
   and checksums.

A **dry run is optional**. Run Release manually to inspect the archives before
tagging, for example after changing the installer or package layout. It builds
and tests the selected product on all three platforms without publishing.
The tag builds fresh archives, so routine releases can skip the dry run.

For local packaging, run either command on the target platform. On Linux,
install `dpkg-deb`, `readelf` and `rpmbuild` for the archive step. Release CI
uses native Ubuntu 22.04 runners on each Linux architecture to keep the glibc
baseline at 2.35. When checking packaging changes, verify the
[download names](install.md#linux-downloads) and metadata for both architectures.
Mac builds are ad-hoc signed and unnotarized.

```sh
cargo run --locked -p readback-bundle -- production --product terminal --out dist --archives
cargo run --locked -p readback-bundle -- production --product desktop --out dist --archives
```

## How updates work

Terminal owns the installer and the GitHub latest release link. Its first
promotion creates the `distribution` branch with `install.sh` and a two-column
`stable` file. A Terminal-only index supports fresh installs. Announce the
combined 0.9.x migration once both products are available.

Desktop tags and manual Desktop dry runs use the installer and stable CLI
from the same promotion. Promote Terminal with the ARM64 Linux archive
before running the first ARM64 Desktop release. Every Desktop package test
in the release workflow needs a published CLI for its architecture.
If a Desktop layout change requires a new installer, release Terminal
with support for the change first.

```text
desktop 0.2.0
terminal 0.1.1
```

After verifying the downloads, promotion updates only the selected version
entry. Only Terminal can replace the installer. Its promotion updates GitHub's
latest release link after the branch push succeeds. Promotions are serialized
and refuse older versions. Fix a failed promotion and rerun that job without
republishing the tag.

To test without GitHub, set `READBACK_RELEASES_URL` to a local
`file:///absolute/path/to/releases` mirror. Place the index at `stable` in
that directory and the archives and `SHA256SUMS` under `download/<tag>/`.
Use `READBACK_STABLE_URL` for a separate index. An exact pin bypasses the
index for that product. Always use a temporary home and prefix for testing.

## Compatibility

The CLI checks the running app’s socket protocol before sending a document.
The first protocol is 1. Keep it stable across product releases. For a
breaking change, coordinate support in both readers before enabling new
requests or markup. A pre-split app doesn’t advertise a protocol. Restart
Desktop after upgrading it.

Terminal builds run their socket contract tests without a GUI. Desktop
release builds install the stable CLI in a temporary prefix and run the
package tests with that command. The regular platform jobs build both
products from the checkout and test them together, including migration
and removal.

The combined 0.9.x line is historical. New package names distinguish the
0.1.0 versions from those releases. Never compare the old combined number
with a component version.

## Optional local mutation testing

Use `./dev mutate` to check whether the tests in `readback-core` catch small
changes in behavior. Start with one file from the workspace root.

```sh
./dev mutate --file packages/core/src/question.rs
```

Only mutation testing needs [cargo-gamma](https://github.com/microsoft/ox-tools/tree/main/crates/cargo-gamma).
The command uses the pinned version if it is on your path. Otherwise it
downloads the crate, verifies its checksum and builds the tool once under
`target/tools`. CI and release builds skip mutation testing.

Open `target/cargo-gamma/gamma-report.html` to review surviving mutations.
After improving a test, run `./dev mutate --only-survivors` to retry the survivors
from the last report. Run `./dev mutate` for all of core.
