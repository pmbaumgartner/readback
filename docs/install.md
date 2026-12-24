# Install and update Readback

Run this on the machine where the Markdown and your agent live. The installer supports Apple silicon Macs running macOS 14 or later and Linux on 64-bit Intel, AMD or ARM processors with glibc 2.35 or later.

```sh
curl -fsSL https://raw.githubusercontent.com/pmbaumgartner/readback/distribution/install.sh | sh
```

The default install includes the terminal reader, CLI and agent skill. Run `readback --version` to check it. If your shell can't find the command, run `export PATH="$HOME/.local/bin:$PATH"` and add that line to your shell profile.

The first interactive install offers [agent setup](agents.md). To skip the prompt append `-s -- --no-setup` after `sh`. Upgrades and unattended installs skip it automatically.

## Linux downloads

The installer chooses the download automatically. For a manual download, check `uname -m` on the machine that will run Readback.

| Linux machine | Archive suffix | Debian | RPM |
| --- | --- | --- | --- |
| Intel or AMD (`x86_64`) | `linux-x86_64.tar.gz` | `amd64` | `x86_64` |
| ARM64 (`aarch64` or `arm64`) | `linux-aarch64.tar.gz` | `arm64` | `aarch64` |

## Add Desktop

For a window or a review that waits for approval, install both products with one command.

```sh
curl -fsSL https://raw.githubusercontent.com/pmbaumgartner/readback/distribution/install.sh | sh -s -- --with-desktop
```

Adding Desktop keeps your preferred viewer. Try `readback handoff draft.md --viewer desktop` once or choose Desktop in `readback setup`. An SSH host needs its own local viewer.

## Updates and removal

Rerun the default installer to update Readback alone. Use `--desktop-only` for the app alone or `--with-desktop` for both. On Linux, rerun `--desktop-only` to restore a missing app executable, menu entry or icon.

The first upgrade from the old combined installation migrates both readers together. If you used custom directories, pass the same `--prefix`, `--bin-dir` and `--app-dir` values. On Mac, migrate before replacing the old app by hand.

Versions are independent. Pin a particular combination with `--with-desktop --terminal-version 0.1.0 --desktop-version 0.1.0`. Run `readback doctor` to check the CLI, optional app and running socket protocol.

If a version has no download for your architecture, the installer stops before replacing either product. Retry without the version pin to get the current release. If Desktop is unavailable, use the default command to install Terminal on its own.

- `readback uninstall --desktop` removes the app and leaves the CLI, skill and preferences. Quit Desktop first. Without the CLI, move the Mac app to the Trash or run the Linux installer with `--remove-desktop`.
- `readback uninstall` removes the CLI and managed agent integration. Add `--all` to remove both products. Data and logs are kept unless you add `--data`. The configuration file is preserved.
- Every `readback uninstall` lists what it will remove and asks first. Use `--dry-run` for the list alone. A script needs `--yes`.
- On Linux, [release downloads](https://github.com/pmbaumgartner/readback/releases) include separate deb and RPM packages named `readback-terminal` and `readback-desktop`. Use your package manager to replace the old combined `readback` package or remove native packages. Run `readback setup --remove` before removing the command.
