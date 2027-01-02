# rCommander

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="crates/rcommander/resources/brand/rCommander-logo-dark.svg">
  <img src="crates/rcommander/resources/brand/rCommander-logo.svg" alt="rCommander" width="480">
</picture>

A two-panel file manager written in Rust.

- Two panels with tabs; each panel shows either the file list or a terminal, whose output can be
  searched. The lists offer a
  folder tree, thumbnails, git status, your own column sets, and refresh themselves when a
  folder changes. Beside them, optional columns: your drives and servers on the left (with your
  standard folders and foldable sections on request, a share there with a button that disconnects
  it; the folders are also in the drive menu), a docked Quick View on the right (with an inspector
  of the entry's facts and permissions under it on request).
  An optional breadcrumb path bar shows each folder's item count and free space.
  Extra spacing between the rows of the lists is a setting.
- WSL distributions, SSH servers, network drives (Windows and macOS) and phones or cameras on USB
  (MTP, Windows and Linux) in the drive bar, next to the local drives; each open server
  connection has a button there that leads back to it or disconnects it.
- S3-compatible storage as a drive, through a bundled plugin that reaches only the address you
  entered and never sees your keys; plugins can add drives and connections of their own.
- A small SSH connection manager: servers, keys, credentials, login scripts and one-time codes
  for two-factor logins, stored encrypted behind an optional master password; inventory plugins
  keep connections in step with NetBox, Proxmox or another system, and a secret source plugin can
  take a password from a password manager or a server when a connection opens.
- Copying local to remote and remote to remote over SFTP and FTP/FTPS, with rename masks; within
  one SSH server the server copies larger files itself, if it can;
  multi-rename; files on a server open for editing through a local copy whose saves go back up.
  SSH connections can go through jump hosts or a SOCKS5 or HTTP proxy, forward ports and log in
  with OpenSSH user certificates.
- Facts from inside your files, such as a picture's width: as columns, as a condition in Find files, in
  new names in multi-rename and when synchronizing folders.
- Your own commands, a Start menu, button bars with icons (they import Total Commander's .bar
  files) and internal associations; find files inside archives and through Everything, with searches
  saved under a name, duplicate files and a disk usage view; archives changed in place.
- A viewer (Lister and Quick View) whose bundled plugins colour JSON (with JSONC, JSON5 and
  JSON Lines), XML, YAML, CSV, SQL, configuration files, shell, PowerShell, batch and Python
  scripts, Dockerfiles, Makefiles, server configuration (nginx, Apache, SSH), diffs, logs, web code, SVG,
  C-like languages from C to Rust, Terraform/HCL, Protocol Buffers, GraphQL, Ruby, Perl, Lua,
  VBScript, reStructuredText, LaTeX, BibTeX, Visual Studio solutions and to-do lists - chosen by
  the file's extension or its whole name - and show Office documents, the text of PDFs and the
  details of pictures, audio and video. Built in: certificates and keys with their checks (no
  private key is ever shown), coloured .env and other credential files that no plugin sees, and
  a Markdown preview with coloured code. A log file can be followed as it grows, also on a server.
- A check for viruses, off until you switch it on: it hands the files you select to the virus
  scanner your computer already has (on Linux and macOS ClamAV) and shows what that scanner says.
  rCommander has no virus scanner of its own, and "No finding" is no promise that a file is
  harmless.
- Colour themes for the whole window and the terminal, built in or your own, switched from the
  command palette or a key, and a theme per connection or WSL distribution so each server's
  panel and terminal stand out.
- Workspaces: both panels' tabs, servers and terminals saved under a name and brought back in
  one step.
- A portable mode that keeps all data beside the program.
- Most actions are also available to AI agents through a built-in MCP server; what only a person may
  decide stays in the window. With Code Mode (off by default) an agent sends one small program that
  reads many folders and returns only the answer.
- In English, German, French and Spanish.

Website: <https://rcommander.net>

## Status

Early development: expect rough edges and changes between releases. What each release changed
is in [CHANGELOG.md](CHANGELOG.md). Every release ships for Windows, Linux and macOS.

## Download

Every release is on [GitHub Releases](https://github.com/degoya/rCommander/releases), and the
current one on [rcommander.net](https://rcommander.net). No installer and no administrator rights
are needed:

- **Windows x64**: unpack the zip anywhere and start `rcommander.exe`.
- **Linux x64 and arm64** (glibc 2.39 or newer, e.g. Ubuntu 24.04): unpack the tarball and start
  `./rcommander`.
- **macOS, Apple Silicon and Intel**: unzip it and move `rCommander.app` to *Applications*. The
  app is not notarised, so open it the first time with a right-click and *Open*.

From a terminal, `rcommander <folder or file>` shows that folder in the active panel, or the file's
folder with the file selected when it is listed; `rcommander <left> <right>` shows the first path in
the left panel and the second in the right one (write `./mcp` or `-- mcp` for a path named like a
subcommand or `help`).

Every release lists its files with their SHA-256 in `SHA256SUMS`, carries a CycloneDX software
bill of materials (SBOM) for rCommander and for its bundled plugins, and a `.deb` and an `.rpm`
package for each Linux architecture. An unpacked package updates itself: by default a new
version installs when you quit rCommander (Settings > Updates).

To carry rCommander on a USB stick with its settings, connections and plugins, unpack the Windows
zip or the Linux tarball there and choose *Make this copy portable...* in the database dialog
(Configuration > Database...): from the next start the data lives in `data` next to the program.

### Package managers

```bash
brew install --cask degoya/rcommander/rcommander   # macOS (Homebrew)
brew install degoya/rcommander/rcommander          # Linux (Homebrew)
scoop bucket add rcommander https://github.com/degoya/scoop-rcommander
scoop install rcommander                           # Windows (Scoop)
winget install degoya.rCommander                   # Windows (winget)
```

winget lists each version once Microsoft has reviewed it.

Debian, Ubuntu and Fedora install from the signed apt and dnf repository; its page
<https://degoya.github.io/rcommander-packages> shows the two files to add. An installation through
a package manager is updated by it (`brew upgrade`, `scoop update`, `winget upgrade`,
`apt upgrade`, `dnf upgrade`); rCommander's update window then shows that command instead of
installing the update itself.

## Documentation

The handbook is the [wiki](https://github.com/degoya/rCommander/wiki): installation, first steps,
the panels, connections, the terminal, plugins, the keyboard shortcuts and the MCP server.

## Building from source

```bash
git clone https://github.com/degoya/rCommander.git
cd rCommander
cargo build --release --locked
```

The pinned Rust toolchain installs itself on the first build (`rust-toolchain.toml`). The
handbook's [Installation](https://github.com/degoya/rCommander/wiki/installation) page covers the
cross-build for Windows from WSL2; [scripts/README.md](scripts/README.md) lists the checks and
packaging scripts.

## Contributing

Bug reports and ideas are welcome as issues. This repository is an export of the development
repository, refreshed at every release: a pull request is a proposal that is applied by hand,
with credit. [CONTRIBUTING.md](CONTRIBUTING.md) explains how, and [SECURITY.md](SECURITY.md) how
to report a vulnerability privately.

## Thanks

- [dogsventuring-sascha](https://github.com/dogsventuring-sascha) contributed the macOS look: the
  menus in the system's menu bar, Cmd as the shortcut key, the Mac's colours, accent and fonts
  and the transparent title bar.

## Built with rCubes

Most controls of the interface come from [rCubes](https://github.com/degoya/rCubes), building blocks
for iced by the same author, under MIT or Apache-2.0. They are free to use in your own programs.

## Privacy

rCommander collects nothing about you and has no telemetry and no crash reports. Its settings,
connections, keys and credentials stay in its database on your computer, the secrets encrypted.

- **Update check**: by default rCommander asks github.com once a day whether a new version is
  out. GitHub sees your IP address and the version you run, as with any download; the request
  carries nothing else. Turn it off under Settings > Updates; *Check now* still works.
- **Connections**: rCommander reaches a server, a mirror or an inventory system only when you
  set it up or open it.
- **MCP**: the built-in MCP server listens on your own computer only (127.0.0.1) and needs its
  access token. An AI agent you connect passes what it reads through rCommander to the provider
  of its AI client, possibly in another country; the rights under Settings > MCP server decide
  what it may read. rCommander itself contains no AI.

## Trademarks

Total Commander, Double Commander, Windows and macOS are trademarks or names of their respective
owners, used here only to describe rCommander. rCommander is an independent project, not
affiliated with, endorsed or sponsored by any of them.

## Disclaimer

This software is provided "as is", without warranty of any kind, express or implied. To the extent permitted by applicable law, the author accepts no liability for any damage or loss, including loss of data, arising from the use of or the inability to use this software. You use it at your own risk.

**Haftungsausschluss:** Die Software wird ohne jede Gewähr bereitgestellt. Soweit gesetzlich zulässig, übernimmt der Autor keine Haftung für Schäden oder Verluste, einschließlich Datenverlust, die durch die Nutzung oder die Nichtnutzbarkeit der Software entstehen. Die Nutzung erfolgt auf eigenes Risiko.

## Licence

Copyright © 2026 Alexander Herling / DEGOYA.digital

rCommander is free software: you may pass it on and change it under the terms of the GNU General
Public License, version 3 or (at your option) any later version, see [LICENSE](LICENSE). It is
distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY, without even the implied
warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE, to the extent permitted by
applicable law. The third-party material it contains and its licences are listed in
[NOTICE](NOTICE).
