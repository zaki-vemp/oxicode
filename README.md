<div align="center">

<img src="packaging/icons/oxide-code-128.png" alt="OxideCode icon" width="88" height="88" />

# OxideCode

**A pure-Rust native desktop code editor with a built-in multi-agent ACP harness, LSP IntelliSense, Git workbench, and three switchable layouts.**

No Electron. No embedded webview. Built with [egui/eframe](https://github.com/emilk/egui) for **macOS, Windows, and Linux**.

<p>
  <a href="https://github.com/zaki-vemp/oxicode/releases/latest"><strong>⬇ Download Latest Release</strong></a>
  &nbsp;·&nbsp;
  <a href="#videos"><strong>▶ Watch Videos</strong></a>
  &nbsp;·&nbsp;
  <a href="#screenshots"><strong>🖼 Screenshots</strong></a>
  &nbsp;·&nbsp;
  <a href="#features"><strong>✨ Features</strong></a>
  &nbsp;·&nbsp;
  <a href="https://github.com/zaki-vemp/oxicode/actions/workflows/release.yml"><strong>Nightly CI Builds</strong></a>
</p>

<p>
  <a href="https://github.com/zaki-vemp/oxicode/releases/latest"><img src="https://img.shields.io/github/v/release/zaki-vemp/oxicode?label=download&color=eb5e34&style=flat-square" alt="Latest Release" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-blue?style=flat-square" alt="Apache-2.0 License" /></a>
  <img src="https://img.shields.io/badge/platforms-macOS%20%7C%20Windows%20%7C%20Linux-2ea44f?style=flat-square" alt="Platforms" />
  <img src="https://img.shields.io/badge/built%20with-Rust%20%2B%20egui-orange?style=flat-square" alt="Built with Rust and egui" />
</p>

<br />

<img src="docs/screenshots/horizon/horizon-agent-panel.png" alt="OxideCode Horizon layout with ACP Agent harness in Oxide Carbon" width="100%" />

</div>

---

OxideCode is an independent editor under active development, inspired by the VS Code workbench — not a feature-complete or pixel-identical VS Code replacement.

## Download

**[⬇ Download the latest OxideCode installers](https://github.com/zaki-vemp/oxicode/releases/latest)** — browse [all releases](https://github.com/zaki-vemp/oxicode/releases), or grab the latest untagged builds attached to runs of the `release` workflow under [GitHub Actions](https://github.com/zaki-vemp/oxicode/actions/workflows/release.yml).

| Platform | Package | Install / Run |
| --- | --- | --- |
| **macOS 11+** (Apple silicon & Intel) | `OxideCode-<version>-macos-universal.dmg` / `.zip` | Drag to Applications; first launch: right-click → **Open** |
| **Windows 10/11** (x64) | `OxideCode-<version>-windows-x64-setup.exe` / `.zip` | Per-user or all-users installer (optional PATH & context menu) or portable `.zip` |
| **Debian, Ubuntu, Mint, Pop!\_OS** | `oxide-code_<version>_amd64.deb` / `_arm64.deb` | `sudo apt install ./oxide-code_*.deb` |
| **Fedora, openSUSE, RHEL** | `oxide-code-<version>.x86_64.rpm` / `.aarch64.rpm` | `sudo dnf install ./oxide-code-*.rpm` |
| **Any Linux** | `OxideCode-<version>-x86_64.AppImage` / `-aarch64.AppImage` / `.tar.gz` | `chmod +x` and run, or extract the portable `.tar.gz` |

Every GitHub Release includes a `SHA256SUMS` checksum file. The macOS build is ad-hoc signed, not notarized: on first launch right-click **OxideCode** in Applications and choose **Open**. To cut a new release, push a tag such as `v0.1.5`.

## Videos

Two walkthrough recordings captured directly from the running native app at `1360×840`, `30 fps`. Click either preview to open the full MP4 file. *(GitHub strips inline relative `<video>` tags in Markdown READMEs.)*

| **Video 1 · Horizon Architecture & Workbench Tour** (`0:28`) | **Video 2 · ACP Agent Harness, Layouts & Themes** (`0:33`) |
| --- | --- |
| [<img src="docs/demo/oxide-horizon-poster.jpg" alt="Watch Video 1: Horizon Architecture and Workbench Tour" width="100%" />](docs/demo/oxide-horizon-demo.mp4) | [<img src="docs/demo/oxide-agent-workflow-poster.jpg" alt="Watch Video 2: ACP Agent Harness, Layouts and Themes" width="100%" />](docs/demo/oxide-agent-workflow-demo.mp4) |
| Explores the 3-plane Horizon canvas: Launchpad, editor tabs & minimap hunk radar, live side-by-side Git diff, cursor-tracking Symbols map, Checks, Settings, and theme switching. | Walks through the built-in ACP Agent panel: 5 coding agents, model/thinking-effort/mode pickers, custom context modal, full-screen Agent view, Studio & Classic layouts, and Solarized themes. |
| [Open MP4 (`1.5 MB`)](docs/demo/oxide-horizon-demo.mp4) · [Interactive showcase](docs/showcase/index.html) | [Open MP4 (`3.0 MB`)](docs/demo/oxide-agent-workflow-demo.mp4) |

## Screenshots

Every screenshot is captured straight from OxideCode's native framebuffer — no mockups. See [docs/screenshots.md](docs/screenshots.md) for the complete full-resolution gallery.

### Built-in ACP Agent Harness

| Agent Switcher (5 Coding Agents) | Model & Thinking Effort Picker |
| --- | --- |
| <img src="docs/screenshots/horizon/horizon-agent-switcher.png" alt="ACP Agent switcher popup showing Claude, Antigravity, Codex, OpenCode, and Devin CLI" width="100%" /> | <img src="docs/screenshots/horizon/horizon-agent-model.png" alt="Model and thinking effort picker inside Oxide Blueprint theme" width="100%" /> |
| **Custom Context Attachment Modal** | **Full-Screen Maximized Agent Mode** |
| <img src="docs/screenshots/horizon/horizon-agent-context.png" alt="Structured custom context attachment modal" width="100%" /> | <img src="docs/screenshots/horizon/horizon-agent-maximized.png" alt="Maximized full-screen ACP Agent view with inline diff review" width="100%" /> |

### Three Switchable Layouts & 20 Built-In Themes

| Horizon · Oxide Carbon Editor & Terminal | Horizon · Side-by-Side Git Diff & Timeline |
| --- | --- |
| <img src="docs/screenshots/horizon/horizon-carbon-code.png" alt="Horizon layout with Oxide Carbon theme, terminal, Git changes, and commit timeline" width="100%" /> | <img src="docs/screenshots/horizon/horizon-carbon-diff.png" alt="Side-by-side syntax-highlighted Git diff in Horizon" width="100%" /> |
| **Horizon · Launchpad** | **Horizon · Live Symbols Code Map** |
| <img src="docs/screenshots/horizon/horizon-launchpad.png" alt="OxideCode Launchpad with quick actions and working tree summary" width="100%" /> | <img src="docs/screenshots/horizon/horizon-carbon-symbols.png" alt="Cursor-tracking Symbols inspector in Horizon" width="100%" /> |
| **Horizon · Oxide Blueprint Command Palette** | **Horizon · Oxide Alabaster Settings** |
| <img src="docs/screenshots/horizon/horizon-blueprint-palette.png" alt="Command palette in Oxide Blueprint theme" width="100%" /> | <img src="docs/screenshots/horizon/horizon-alabaster-settings.png" alt="Layout switcher and theme cards in Oxide Alabaster" width="100%" /> |
| **Studio · Oxide Tide + Agent Panel** | **Studio · Solarized Dark** |
| <img src="docs/screenshots/studio-tide-agent.png" alt="Studio floating-island layout with Oxide Tide and Agent panel" width="100%" /> | <img src="docs/screenshots/studio-solarized-dark.png" alt="Studio layout with Solarized Dark theme" width="100%" /> |
| **Horizon · Solarized Light + Symbols** | **Classic · VS Code Dark Modern + Agent** |
| <img src="docs/screenshots/horizon/horizon-solarized-light.png" alt="Horizon layout with Solarized Light theme" width="100%" /> | <img src="docs/screenshots/classic-agent-dark.png" alt="Classic VS Code Dark Modern layout with ACP Agent panel" width="100%" /> |

### Native File Previews & Extensions

| Excel / ODS Worksheet Table | JSON Tree & Strict Formatter |
| --- | --- |
| <img src="docs/screenshots/spreadsheet.png" alt="Excel worksheet table preview" width="100%" /> | <img src="docs/screenshots/json-tree.png" alt="JSON tree preview with beautify and minify controls" width="100%" /> |
| **Inline PDF Page Preview** | **Imported VS Code Themes & Snippets** |
| <img src="docs/screenshots/pdf.png" alt="Inline PDF page preview" width="100%" /> | <img src="docs/screenshots/extensions.png" alt="Extensions panel with loaded themes and snippets" width="100%" /> |

More previews — Image/SVG, DOCX text extraction, video poster, Classic workspace, and Light Modern — are in [docs/screenshots.md](docs/screenshots.md).

## Features

### Built-in Multi-Agent ACP Harness
- Dedicated right-side **Agent** panel across all three layouts (tab inside Horizon's Right Live Inspector; dedicated panel/island in Studio and Classic), plus **full-screen maximize mode** for focused conversation and diff review.
- Connects to **5 coding agents** — **Claude**, **Antigravity (`agy`)**, **Codex**, **OpenCode**, and **Devin CLI** — over native ACP JSON-RPC 2.0 (`stdio`) or direct streaming CLI bridges.
- **Unified composer** with upward-opening pickers for **Agent**, **Execution Mode** (`Accept edits`, `Auto`, `Plan`, `Ask first`, `Bypass permissions`), **Model**, and **Thinking Effort** (live ACP `configOptions` or curated CLI presets), plus smart paste interception.
- **Structured context attachments**: attach workspace files, editor selections, pasted text snippets, and custom titled notes (such as compiler errors or logs).
- **Live streaming review**: collapsible thinking blocks, tool call status cards, plans, permission prompts, pre-turn workspace snapshots, and inline file-change diff cards with per-file and bulk **Accept / Reject**.
- Built-in dialogs for custom context editing, per-agent settings/overrides, and the raw protocol log.

### Three Switchable Window Layouts
- **Horizon** *(default)*: three-plane spatial architecture with a Left Navigator (pinned open files + workspace tree), Center Code Canvas (pill tabs, contextual Git delta ribbon, scroll-accurate minimap hunk radar), simultaneous Right Live Inspector (`Git`, `Symbols`, `Checks`, `Agent`), Top Omnibar Bridge, and centered Floating Bottom Command Dock.
- **Studio**: floating island layout with a left pill rail and segmented panel controls.
- **Classic**: edge-to-edge VS Code inspired workbench.
- Switch anytime via the bottom-right dock pill, **View → Layout**, Settings, or `OXIDE_LAYOUT=horizon|studio|classic`.

### Source Control, GitLens Supercharged & Diff View
- Real Git status, stage/unstage, commit (including commit all, amend, commit & push/sync, undo last commit), discard confirmation, branch create/switch/rename/delete, merge/rebase, stash create/apply/pop/drop, tags, remotes, fetch/pull/push/sync, publish, PR helpers, and open-on-web actions via the Git CLI.
- **Curved-lane commit history graph** with expandable commit file changes and read-only diffs right in the Timeline and SCM Graph.
- **Side-by-side and inline diff viewer** with word-level change highlights, syntax coloring on both sides, unchanged-region folding, overview ruler, and per-hunk actions — shared across Git diffs and local "diff vs saved".
- **GitLens Supercharged**: dedicated GitLens workbench (Current Line Blame card, **Line History**, **File History**, **Branches**, **Stashes with file peek**, **Tags**, **Remotes**, **Contributors leaderboard**, **Commit Search** including `-S` code pickaxe, and **Compare Any Two Refs**), plus toggleable **Inline Blame**, **Gutter Blame Annotations**, and a **Gutter Age Heatmap** strip.

### Built-In Native Extensions Suite & Extensions Hub
Toggle, search, open, and configure 7 first-class native Rust extensions from the redesigned **Extensions Hub** (`Ctrl+Shift+X`), surfaced cleanly across **Horizon**, **Studio**, and **Classic** layouts alongside VSIX theme/snippet imports:
- **GitLens Supercharged**: full Git inspection, blame gutter, age heatmap, stash file peek, contributor stats, commit search, and ref diffing.
- **Docker & Containers**: manage `docker` / `podman` containers with live CPU/memory stats, clickable port mappings, Start/Stop/Restart/Remove, **interactive shell attach in the integrated PTY terminal**, searchable **Container Logs**, **Structured Resource Inspect**, **Compose stacks**, **Images** (Pull/Quick-Run/Prune), **Volumes**, and **Networks**.
- **Error Lens**: renders LSP and compiler diagnostics inline at the end of offending lines with soft row tints, severity filters, `source(code)` hover details, and click-to-copy.
- **REST API Client**: visual Thunder Client-style HTTP request builder (`GET`/`POST`/`PUT`/`PATCH`/`DELETE`/`HEAD`/`OPTIONS`), query params, headers, Bearer/Basic/API-Key auth, JSON/raw/form body with prettifier, formatted response inspector, saved collections, history, `.http`/`.rest` file discovery, and **Copy as cURL**.
- **TODO Tree & Code Bookmarks**: gitignore-aware workspace scanner for `TODO`, `FIXME`, `BUG`, `HACK`, `NOTE`, and `OPTIMIZE` comments with tag-pill filtering and File/Tag grouping, plus persistent line bookmarks (`Ctrl+Alt+K`) with gutter ribbons and custom notes.
- **Project Tasks & Local Ports**: auto-discovers runnable targets from `Cargo.toml`, `package.json` (`pnpm`/`yarn`/`bun`/`npm`), `Makefile`, `Justfile`, and `docker-compose.yml` for 1-click terminal execution, paired with a live listening TCP ports monitor (copy/open URL, test in REST Client, or stop PID).
- **SQLite Explorer**: auto-discovers `.db`/`.sqlite`/`.sqlite3` databases, inspects tables/views/columns/row counts, runs SQL queries (`Ctrl+Enter`) in a Center Data Grid Workbench with read-only mode and CSV copy.

### Surgical Timespan Un-Patch & Local Edit History
- Persistent content-addressed **local edit timeline** (save & idle snapshots, up to 2,000 entries) so you can roll back edits even without Git commits.
- **3-way surgical reverse-patch engine** over local edit history or Git commit ranges: classifies each hunk as `Clean`, `PartialOverlap`, `Overwritten`, or `AlreadyReverted` so you can strip earlier code without clobbering newer edits made afterwards.
- Atomic apply with automatic **pre-patch rollback points** and 1-click undo. Open via the menu or Command Palette (**Surgical Timespan Un-Patch…**).

### Editing, Navigation, Search & Terminal
- Activity bar / dock, explorer with inline new file/folder/rename, tabs, breadcrumbs, editor title-bar actions, More Actions menu, outline/symbols, status bar, command palette, quick-open, and resizable side/bottom panels.
- Native text editing, undo/redo, per-file cursor state, regex find/replace, and syntax highlighting for **39 languages** (40 modes including plain text).
- **LSP IntelliSense** (completion, hover docs, parameter hints, go to definition, diagnostics with squiggles, formatting) with keyword/word/snippet fallback when no server is installed.
- Workspace search with literal/regex/case/whole-word matching, include/exclude globs, gitignore support, cancellation, and validated buffer replacements.
- **Integrated PTY terminal sessions and split panes**, backed by the OS shell.
- Cargo check, clippy, build, test, run, rustfmt, compiler diagnostics, and Rust project scaffolding. *(Rust and Git tooling must be installed separately.)*
- Save/discard/cancel prompts when closing dirty tabs, switching workspaces, or quitting; closed buffers release their cached contents.

### 20 Built-In Themes & Local VSIX Extensions
- **9 Oxide palettes**: Oxide Carbon, Alabaster, Blueprint, Ember, Tide, Grove, Noir, Paper, and Frost.
- **6 official VS Code themes** from upstream: Dark Modern, Light Modern, Dark+, Light+, Dark High Contrast, and Light High Contrast (see [theme provenance](src/assets/vscode-themes/SOURCE.md)).
- **5 classic palettes**: Tokyo Night, Catppuccin Mocha, Monokai, Solarized Dark, and Solarized Light.
- Local `.vsix` / unpacked extension loading for JSON/JSONC color themes (with `include` inheritance) and basic snippets — read directly from the original package with zero JavaScript execution.

### Native File Previews
- Image/SVG previews with fit/zoom, CSV/TSV and Excel/ODS worksheet tables with row filters, inline PDF pages, selectable DOCX text, video posters with system-player handoff, and JSON/JSONC source/tree views with strict beautify/minify validation.

### Current Limitations
- The split preview is read-only.
- Real breakpoint debugging, LSP rename, find references, code actions, and multiple cursors are not implemented yet.
- The editor uses a whole-document egui text widget, so very large files still need a virtualized editing engine.
- Most VS Code extensions requiring a JavaScript extension host do not run yet (see [Extension compatibility](#extension-compatibility)).
- No measured claim is made that this build uses less memory or CPU than VS Code on comparable workloads.

## Build a runnable package

Install a current stable Rust toolchain (1.88+) and Python 3.11 or newer, then run:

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
native file chooser. **Surgical Timespan Un-Patch…** is available from the
menu and Command Palette.

## File previews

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
`security/advisory-reviews.json`, with review due by 2027-03-31; new or expired
matches fail the CI advisory gate. This is not a claim that the application is
free of vulnerabilities or ready for signed production distribution.

## License

Apache-2.0 — see [LICENSE](LICENSE).
