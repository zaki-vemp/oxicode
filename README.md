# OxideCode

A native Rust desktop code editor with a VS Code inspired workbench, built with
[egui/eframe](https://github.com/emilk/egui). No Electron or embedded webview.
This is an independent editor under development, not a feature-complete or
pixel-identical VS Code replacement.

## Download

Installers are built by GitHub Actions for every tagged release (see
[Releases](https://github.com/zaki-vemp/oxicode/releases)); the latest
untagged builds are attached to runs of the `release` workflow under
[Actions](https://github.com/zaki-vemp/oxicode/actions/workflows/release.yml).

| Platform | Files |
| --- | --- |
| Debian, Ubuntu, Mint, Pop!_OS | `oxide-code_<version>_amd64.deb` / `_arm64.deb` — `sudo apt install ./oxide-code_*.deb` |
| Fedora, openSUSE, RHEL | `oxide-code-<version>.x86_64.rpm` / `.aarch64.rpm` — `sudo dnf install ./oxide-code-*.rpm` |
| Any Linux | `OxideCode-<version>-x86_64.AppImage` / `-aarch64.AppImage` — `chmod +x` and run; or the portable `.tar.gz` |
| Windows 10/11 | `OxideCode-<version>-windows-x64-setup.exe` (per-user or all-users install, optional PATH and "Open with OxideCode" menu), or the portable `.zip` |
| macOS 11+ (Apple silicon and Intel) | `OxideCode-<version>-macos-universal.dmg` or `.zip` |

The macOS build is ad-hoc signed, not notarized: on first launch right-click
OxideCode in Applications and choose **Open**. Every release has a
`SHA256SUMS` file. To cut a release, push a tag such as `v0.1.0`.

## Build a runnable package

Install a current stable Rust toolchain and Python 3.11 or newer, then run:

```sh
./build.sh
```

On Windows, use `./build.ps1` in PowerShell. Alternatively, run
`python scripts/package.py`. The build uses `Cargo.lock` and creates a native
release binary, a portable archive, and a SHA-256 checksum in `dist/`.
Linux/macOS archives use `.tar.gz`; Windows uses `.zip`; macOS includes an
unsigned `.app` bundle. Build on each OS to produce its native package.

For only the executable (Python is not required):

```sh
cargo build --release --locked
./target/release/oxide-code . src/main.rs
```

On Windows, the executable is `target/release/oxide-code.exe`. `make build`,
`make run`, `make package`, and `make check` are also available.
The native app needs an active desktop session and graphics driver.

Linux build dependencies on Debian/Ubuntu:

```sh
sudo apt install build-essential pkg-config libx11-dev libxi-dev libgl1-mesa-dev \
  libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libxkbcommon-dev \
  libwayland-dev libssl-dev libgtk-3-dev
```

Windows requires the Rust MSVC toolchain and Visual Studio C++ build tools.
macOS requires Xcode command-line tools. Packages are portable archives, not
installers; the Linux `.desktop` file expects `oxide-code` on PATH and its icon
in the user's icon theme. Packages are not code signed or notarized.

## Install on this computer (Linux)

```sh
scripts/install.sh                     # build + install into ~/.local
scripts/install-language-servers.sh    # optional: IntelliSense servers
```

`install.sh` installs `~/.local/opt/oxide-code/oxide-code`, links it as
`~/.local/bin/oxide-code`, and adds a desktop entry so OxideCode appears in the
app launcher. The previous binary is kept as `oxide-code.previous`; copy it
back over `oxide-code` to roll back. Set `PREFIX` to install elsewhere and
`SKIP_BUILD=1` to reuse an existing `target/release` build.

## Languages and IntelliSense

Syntax highlighting, outline symbols, and file icons cover Rust, Go,
JavaScript/TypeScript (JSX/TSX, MJS/CJS), Vue, Svelte, Astro, HTML (EJS,
Handlebars, Twig), CSS/SCSS/Sass/Less, JSON/JSONC, PHP and Laravel Blade,
Java, Kotlin (including `build.gradle.kts`), Groovy/Gradle/Jenkinsfile,
YAML (Compose, Kubernetes, Helm, GitHub Actions), Dockerfile/Containerfile,
Makefile, Shell, Python, Lua, Dart, Ruby, Swift, C/C++/Objective-C, C#, SQL,
TOML, XML, Markdown/MDX, `.env`/`.properties`/INI, Protocol Buffers, GraphQL,
Terraform/HCL, Nix, and CMake.

IntelliSense comes from standard Language Server Protocol servers, started
on demand when a matching file is opened (one per project root):

| Files | Server |
| --- | --- |
| Rust | rust-analyzer |
| JS/TS/JSX/TSX | typescript-language-server |
| Vue / Svelte / Astro | @vue/language-server 2 / svelte-language-server / @astrojs/language-server |
| HTML, Blade, CSS/SCSS/Less, JSON | vscode-langservers-extracted |
| PHP | intelephense (or phpactor) |
| Go, go.mod | gopls |
| YAML, Docker Compose | yaml-language-server (SchemaStore schemas) |
| Helm templates | helm_ls |
| Dockerfile | dockerfile-language-server-nodejs |
| Makefile | autotools-language-server |
| Java | jdtls (Java 21+) |
| Kotlin | kotlin-lsp or kotlin-language-server |
| Python, Lua, Bash, TOML, Dart, C/C++, Terraform, XML, Ruby | pyright, lua-language-server, bash-language-server, taplo, dart, clangd, terraform-ls, lemminx, ruby-lsp |

Features: completion as you type (`Ctrl+Space` to force; `Enter`/`Tab` to
accept, auto-imports included), hover documentation, parameter hints, go to
definition (`F12` or `Ctrl`+click), diagnostics with squiggles and Problems
entries, and **Format Document** (`Shift+Alt+F`) through the server.
Without a server, completion falls back to keywords, words in the file, and
loaded snippets, and `F12` jumps to declarations found in the current file.

The status bar shows the server for the active file. A warning there means
it is not installed: click it to copy the install command, then click again
after installing to retry. `scripts/install-language-servers.sh` installs the
npm-based servers into `~/.local/share/oxide-code/lsp` (no sudo); add `--rust`,
`--go`, `--java`, `--kotlin` or `--all` for the rest. Servers are also found on
`PATH`, in the project's `node_modules/.bin`, and in common user folders
(`~/.cargo/bin`, `~/go/bin`, nvm, …). Override a command with an environment
variable such as `OXIDE_LSP_GOPLS="/opt/gopls"`; set `OXIDE_NO_LSP=1` to
disable servers entirely.

## Available features

- **Three switchable window layouts** (`Horizon`, `Studio`, and `Classic`):
  - **Horizon**: three-plane architecture with a Left Navigator (pinned open files + workspace tree), Center Code Canvas (pill tabs, contextual Git delta ribbon, scroll-accurate minimap hunk radar), simultaneous Right Live Inspector (`Git` with curved-lane commit timeline, cursor-tracking `Symbols` map, and `Checks`), Top Omnibar Bridge, and a centered Floating Bottom Command Dock. Switch anytime via the bottom-right dock pill, `View → Layout`, Settings, or `OXIDE_LAYOUT=horizon|studio|classic`. See the [30 fps demo recording](docs/demo/oxide-horizon-demo.mp4) and [interactive showcase](docs/showcase/index.html).
  - **Studio**: floating island layout with a left pill rail and segmented panel controls.
  - **Classic**: edge-to-edge VS Code inspired layout.
- Activity bar / dock, explorer, tabs, breadcrumbs, outline, status bar, menus, command
  palette, quick-open, and resizable side/bottom panels.
- Native text editing, undo/redo, per-file cursor state, regex find/replace,
  syntax highlighting for nearly 40 languages, and LSP IntelliSense (see above).
  Local diff against the last saved state and Git diffs.
- Real Git status, stage/unstage, commit, discard confirmation, branch display,
  gutter decorations, and optional inline blame through the Git CLI.
- Workspace search with literal/regex/case/whole-word matching, include/exclude
  globs, gitignore support, cancellation, and validated buffer replacements.
- PTY terminal sessions and split terminal panes, backed by the OS shell.
- Cargo check, clippy, build, test, run, rustfmt, compiler diagnostics, and Rust
  project scaffolding. Rust and Git tooling must be installed separately.
- Six official VS Code themes sourced from the upstream repository: Dark
  Modern, Light Modern, Dark+, Light+, and dark/light high contrast. Three
  additional native palette approximations are included. See
  [theme provenance](src/assets/vscode-themes/SOURCE.md).
- Image/SVG previews with fit/zoom, CSV/TSV and Excel/ODS worksheet tables
  with row filters, inline PDF pages, selectable DOCX text, and video posters.
  Full video/audio playback and original Office layouts open in the system app.
- JSON source/tree views, beautify and minify with validation, preserving property
  order and arbitrary-precision numbers. Invalid JSON is never reformatted.
- Local VSIX/unpacked extension loading for JSON color themes and basic snippets,
  including JSONC and `include` inheritance. Extension files are read directly
  from the original package and persist across app restarts.
- Save/discard/cancel prompts when closing dirty tabs, switching workspaces,
  or quitting; closed buffers release their cached contents.

## Extension compatibility

Open Extensions (`Ctrl+Shift+X`), choose **Load VSIX or Extension Folder…**,
enter a local `.vsix` path or folder containing `package.json`, then choose a
loaded theme. **Import Compatible Packages from VS Code** scans standard local
VS Code extension folders. Loaded snippets appear in completion (`Ctrl+Space`);
**Snippets: Insert Snippet…** browses them for the current language. Keep packages at their original
paths. Loaded themes also appear in Settings. The app never executes extension
JavaScript. Basic snippets support nested
defaults, initial mirrored values, first choices, and file/selection variables.
Regex transforms and linked placeholder editing/tab navigation remain unsupported.

**Most VS Code extensions do not run yet.** Language features come from the
language servers above, not from VS Code extensions. Python, GitLens,
Prettier, debuggers, webviews, remote development, and other code extensions
require a compatible extension host and VS Code API bridge. Native Cargo/Git
features do not imply those extensions are installed. Legacy `.tmTheme` and
file-icon themes are not supported; syntax colors map broad token categories,
not every TextMate scope. The Extensions view reports unsupported packages.

See [compatibility details](docs/extension-compatibility.md) and the
[installed-package audit](docs/installed-extension-audit.md). Thirteen local
packages were validated for their native theme/snippet contributions; this
does not mean their code features work.

## Keyboard shortcuts

| Shortcut | Action |
| --- | --- |
| Ctrl/Cmd+P | Quick Open |
| Ctrl/Cmd+Shift+P | Command Palette |
| Ctrl/Cmd+N | Create a new file |
| Ctrl/Cmd+Shift+N | Open the workspace in a new window |
| Ctrl/Cmd+O | Choose one or more files in the system file picker |
| Ctrl/Cmd+K then Ctrl/Cmd+O | Choose a folder in the system folder picker |
| Ctrl/Cmd+Shift+S | Save As |
| Ctrl/Cmd+K then S / W / F | Save all / close all editors / close folder |
| Ctrl/Cmd+Shift+O | Go to symbol in the active file |
| Ctrl/Cmd+L | Select the current line |
| Ctrl/Cmd+S / W | Save / close tab |
| Ctrl+Tab / Ctrl+Shift+Tab | Next / previous tab |
| Ctrl/Cmd+F / H | Find / replace in the editor |
| F3 / Shift+F3 | Next / previous match |
| Ctrl/Cmd+G | Go to line or line and column (e.g. `12:5`) |
| Shift+Alt+F | Format document (JSON, rustfmt, or the language server) |
| Ctrl+Space | Trigger suggestions |
| F12 / Ctrl+click | Go to definition |
| Ctrl/Cmd+, | Settings |
| Ctrl/Cmd+B / J | Toggle sidebar / bottom panel |
| Ctrl/Cmd+Shift+E / F / G / X | Explorer / workspace search / Git / extensions |
| Ctrl/Cmd+` | Toggle terminal |
| Ctrl/Cmd+Shift+` | New terminal |
| Ctrl/Cmd+\ | Toggle split preview |
| F5 | Cargo run (not a debugger) |

**File → Open Recent** lists the last 12 files and folders. Choose **Clear
Recently Opened** in that submenu to clear the list. Linux builds use the GTK 3
native file chooser.

The split preview is currently read-only. Real breakpoint debugging, rename,
find references, code actions, and multiple cursors are not implemented yet. The editor
uses a whole-document egui text widget, so very
large files still need a virtualized editing engine. No measured claim is made
that this build uses less memory or CPU than VS Code on comparable workloads.

## File previews and screenshots

See [screenshots from the running app](docs/screenshots.md).

| Files | Viewer |
| --- | --- |
| PNG, JPEG, GIF, WebP, BMP, ICO, TIFF, SVG | Native image preview, fit/zoom (GIF first frame) |
| CSV, TSV | Read-only table, row filter, source editing toggle |
| XLSX, XLS, XLSB, ODS | Read-only worksheet values and sheet selection |
| PDF | Rasterized page preview, previous/next, fit/zoom |
| DOCX | Selectable document text; system app for original layout |
| MP4, WebM, MKV, MOV, AVI, M4V | Poster preview and Play in System Player |
| DOC, ODT, RTF, PPT/PPTX, ODP, common audio | Open in System App |
| JSON/JSONC | Source and expandable tree; strict JSON beautify/minify |

Install **Poppler** (`pdfinfo`, `pdftoppm`) for inline PDF pages and **FFmpeg**
for video posters. On Ubuntu/Debian: `sudo apt install poppler-utils ffmpeg`.
On macOS: `brew install poppler ffmpeg`. On Windows, put these tools on PATH.
Native image/table/DOCX/JSON previews need no external tools. System viewing
requires a registered desktop app for that format. Viewers do not execute Office
macros or recalculate spreadsheet formulas; Excel values use stored results.

Previews load off the UI thread. The native file limit is 64 MiB (PDF/video
are delegated to their tools), workbook ZIP expansion is capped at 128 MiB,
tables show up to 20,000 rows / 128 columns, and texture sizes are bounded.
The UI offers the system app for larger files. DOCX previews show body text,
not complete page layout. JSONC tree viewing supports comments, but the
strict JSON formatter rejects commented input to avoid deleting comments.

## Settings and resource use

Configuration is stored in `~/.config/oxide-code/config.json` on Linux (or
`$XDG_CONFIG_HOME/oxide-code/config.json`), `~/Library/Application Support/oxide-code/config.json`
on macOS, and `%APPDATA%/oxide-code/config.json` on Windows. Set
`OXIDE_CONFIG_DIR` to isolate an installation or test session.

Syntax layout and outline results are cached until their inputs change.
Dirty-state checks are constant-time, inactive inline blame does not invoke
Git, workspace scans are demand-driven, background searches cancel prior
requests, and command/diagnostic polling does not force unlimited redraws.
Git status is refreshed asynchronously every two seconds while a folder is open.

## Validation

```sh
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
cargo build --locked
python3 scripts/preview_smoke.py --external
```

The preview smoke script creates and checks real PNG, CSV, XLSX and DOCX
fixtures, plus PDF/video when their tools are installed. `--check-preview PATH`
and `--check-extension PATH` provide headless validation from the binary.

Git and PTY integration tests run real local processes. CI validates and
packages the app on Linux, macOS, and Windows. See
[third-party notices](THIRD_PARTY_NOTICES.md) for theme, font, and terminal licenses.

## Hardening status

See [the measured hardening report](HARDENING_REPORT.md) and
[local release/rollback runbook](docs/hardening/runbook.md). Output-panel text is
limited to 2 MiB with 16 KiB lines and bounded streaming queues. Captured Git,
diagnostic, PDF and video helper operations have byte budgets and deadlines.
Workbook XML is preflighted before the legacy spreadsheet parser (256
attributes per element, depth 128, 16 MiB per XML part). Some valid very large
files therefore require their system application.

Known dependency matches remain explicitly reviewed in
`security/advisory-reviews.json`, with review due by 2026-12-02; new or expired
matches fail the CI advisory gate. This is not a claim that the application is
free of vulnerabilities or ready for signed production distribution.
