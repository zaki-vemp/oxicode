//! Known language servers: which files they handle, how to find and start
//! them, and how to install them. Servers are optional external programs;
//! the editor falls back to keyword/word completion without one.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::languages::Language;

pub struct ServerSpec {
    /// Stable id, also used for cache folders.
    pub id: &'static str,
    /// Name shown in the status bar.
    pub name: &'static str,
    /// Alternative commands, tried in order: program followed by arguments.
    pub commands: &'static [&'static [&'static str]],
    /// Nearest-ancestor markers that pick the server root, in priority order.
    pub root_markers: &'static [&'static str],
    /// One-line install instructions shown when the server is missing.
    pub install: &'static str,
}

const fn spec(
    id: &'static str,
    name: &'static str,
    commands: &'static [&'static [&'static str]],
    root_markers: &'static [&'static str],
    install: &'static str,
) -> ServerSpec {
    ServerSpec {
        id,
        name,
        commands,
        root_markers,
        install,
    }
}

pub static RUST: ServerSpec = spec(
    "rust-analyzer",
    "rust-analyzer",
    &[&["rust-analyzer"]],
    &["Cargo.toml"],
    "rustup component add rust-analyzer",
);
pub static TYPESCRIPT: ServerSpec = spec(
    "typescript",
    "TypeScript",
    &[&["typescript-language-server", "--stdio"]],
    &[],
    "npm i -g typescript typescript-language-server",
);
pub static VUE: ServerSpec = spec(
    "vue",
    "Vue",
    &[&["vue-language-server", "--stdio"]],
    &[],
    "npm i -g @vue/language-server@2 typescript",
);
pub static SVELTE: ServerSpec = spec(
    "svelte",
    "Svelte",
    &[&["svelteserver", "--stdio"]],
    &[],
    "npm i -g svelte-language-server",
);
pub static ASTRO: ServerSpec = spec(
    "astro",
    "Astro",
    &[&["astro-ls", "--stdio"]],
    &[],
    "npm i -g @astrojs/language-server typescript",
);
pub static HTML: ServerSpec = spec(
    "html",
    "HTML",
    &[&["vscode-html-language-server", "--stdio"]],
    &[],
    "npm i -g vscode-langservers-extracted",
);
pub static CSS: ServerSpec = spec(
    "css",
    "CSS",
    &[&["vscode-css-language-server", "--stdio"]],
    &[],
    "npm i -g vscode-langservers-extracted",
);
pub static JSON: ServerSpec = spec(
    "json",
    "JSON",
    &[&["vscode-json-language-server", "--stdio"]],
    &[],
    "npm i -g vscode-langservers-extracted",
);
pub static PHP: ServerSpec = spec(
    "php",
    "PHP",
    &[
        &["intelephense", "--stdio"],
        &["phpactor", "language-server"],
    ],
    &["composer.json"],
    "npm i -g intelephense",
);
pub static GO: ServerSpec = spec(
    "gopls",
    "gopls",
    &[&["gopls"]],
    &["go.work", "go.mod"],
    "go install golang.org/x/tools/gopls@latest",
);
pub static YAML: ServerSpec = spec(
    "yaml",
    "YAML",
    &[&["yaml-language-server", "--stdio"]],
    &[],
    "npm i -g yaml-language-server",
);
pub static HELM: ServerSpec = spec(
    "helm",
    "Helm",
    &[&["helm_ls", "serve"]],
    &["Chart.yaml"],
    "Install helm-ls from github.com/mrjosh/helm-ls/releases",
);
pub static DOCKER: ServerSpec = spec(
    "dockerfile",
    "Dockerfile",
    &[&["docker-langserver", "--stdio"]],
    &[],
    "npm i -g dockerfile-language-server-nodejs",
);
pub static MAKE: ServerSpec = spec(
    "make",
    "Makefile",
    &[&["autotools-language-server"]],
    &[],
    "pip install --user autotools-language-server",
);
pub static JAVA: ServerSpec = spec(
    "jdtls",
    "Java (jdtls)",
    &[&["jdtls"]],
    &[
        "settings.gradle",
        "settings.gradle.kts",
        "pom.xml",
        "build.gradle",
        "build.gradle.kts",
        ".project",
    ],
    "Install Eclipse JDT LS (needs Java 21+) so that `jdtls` is on PATH",
);
pub static KOTLIN: ServerSpec = spec(
    "kotlin",
    "Kotlin",
    &[&["kotlin-lsp", "--stdio"], &["kotlin-language-server"]],
    &[
        "settings.gradle.kts",
        "settings.gradle",
        "build.gradle.kts",
        "build.gradle",
        "pom.xml",
    ],
    "Install JetBrains kotlin-lsp (github.com/Kotlin/kotlin-lsp) or kotlin-language-server",
);
pub static PYTHON: ServerSpec = spec(
    "python",
    "Python",
    &[
        &["basedpyright-langserver", "--stdio"],
        &["pyright-langserver", "--stdio"],
        &["pylsp"],
    ],
    &[
        "pyproject.toml",
        "setup.py",
        "setup.cfg",
        "requirements.txt",
    ],
    "npm i -g pyright",
);
pub static LUA: ServerSpec = spec(
    "lua",
    "Lua",
    &[&["lua-language-server"]],
    &[".luarc.json"],
    "Install lua-language-server (github.com/LuaLS/lua-language-server)",
);
pub static BASH: ServerSpec = spec(
    "bash",
    "Bash",
    &[&["bash-language-server", "start"]],
    &[],
    "npm i -g bash-language-server",
);
pub static TOML: ServerSpec = spec(
    "taplo",
    "TOML",
    &[&["taplo", "lsp", "stdio"]],
    &[],
    "cargo install taplo-cli --locked --features lsp",
);
pub static DART: ServerSpec = spec(
    "dart",
    "Dart",
    &[&["dart", "language-server", "--protocol=lsp"]],
    &["pubspec.yaml"],
    "Install the Dart or Flutter SDK",
);
pub static CLANGD: ServerSpec = spec(
    "clangd",
    "clangd",
    &[&["clangd"]],
    &["compile_commands.json", "CMakeLists.txt", ".clangd"],
    "Install clangd from your package manager",
);
pub static TERRAFORM: ServerSpec = spec(
    "terraform",
    "Terraform",
    &[&["terraform-ls", "serve"]],
    &[],
    "Install terraform-ls from releases.hashicorp.com",
);
pub static XML: ServerSpec = spec(
    "xml",
    "XML",
    &[&["lemminx"]],
    &[],
    "Install lemminx (github.com/eclipse/lemminx)",
);
pub static RUBY: ServerSpec = spec(
    "ruby",
    "Ruby",
    &[&["ruby-lsp"], &["solargraph", "stdio"]],
    &["Gemfile"],
    "gem install ruby-lsp",
);

/// The server for a file and the LSP `languageId` to announce, if any.
pub fn for_path(path: &Path) -> Option<(&'static ServerSpec, &'static str)> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let lang = Language::from_path(&path.to_string_lossy());
    Some(match lang {
        Language::Rust => (&RUST, "rust"),
        Language::TypeScript => (
            &TYPESCRIPT,
            if ext == "tsx" {
                "typescriptreact"
            } else {
                "typescript"
            },
        ),
        Language::JavaScript if ext == "qml" => return None,
        Language::JavaScript => (
            &TYPESCRIPT,
            if ext == "jsx" {
                "javascriptreact"
            } else {
                "javascript"
            },
        ),
        Language::Vue => (&VUE, "vue"),
        Language::Svelte => (&SVELTE, "svelte"),
        Language::Astro => (&ASTRO, "astro"),
        Language::Html | Language::Blade => (&HTML, "html"),
        Language::Css => (&CSS, "css"),
        Language::Scss => (&CSS, "scss"),
        Language::Less => (&CSS, "less"),
        Language::Json => (
            &JSON,
            if ext == "jsonc" || name.starts_with("tsconfig") || name.starts_with("jsconfig") {
                "jsonc"
            } else {
                "json"
            },
        ),
        Language::Php => (&PHP, "php"),
        Language::Go => match name.as_str() {
            "go.mod" => (&GO, "go.mod"),
            "go.work" => (&GO, "go.work"),
            "go.sum" => return None,
            _ => (&GO, "go"),
        },
        Language::Yaml if ext == "tpl" || is_helm_template(path) => (&HELM, "helm"),
        Language::Yaml => (
            &YAML,
            if name.contains("compose") {
                "dockercompose"
            } else {
                "yaml"
            },
        ),
        Language::Dockerfile => (&DOCKER, "dockerfile"),
        Language::Makefile => (&MAKE, "make"),
        Language::Java => (&JAVA, "java"),
        Language::Kotlin => (&KOTLIN, "kotlin"),
        Language::Python => (&PYTHON, "python"),
        Language::Lua => (&LUA, "lua"),
        Language::Shell if !name.starts_with('.') || name.ends_with("rc") => (&BASH, "shellscript"),
        Language::Toml => (&TOML, "toml"),
        Language::Dart => (&DART, "dart"),
        Language::C => (&CLANGD, if ext == "m" { "objective-c" } else { "c" }),
        Language::Cpp => (&CLANGD, if ext == "mm" { "objective-cpp" } else { "cpp" }),
        Language::Hcl if ext == "tf" || ext == "tfvars" => (&TERRAFORM, "terraform"),
        Language::Xml => (&XML, "xml"),
        Language::Ruby => (&RUBY, "ruby"),
        _ => return None,
    })
}

/// `templates/*.yaml` inside a Helm chart is Go-templated YAML.
fn is_helm_template(path: &Path) -> bool {
    let mut dir = path.parent();
    let mut under_templates = false;
    while let Some(d) = dir {
        if d.file_name().is_some_and(|n| n == "templates") {
            under_templates = true;
        } else if under_templates && d.join("Chart.yaml").is_file() {
            return true;
        }
        dir = d.parent();
    }
    false
}

/// Root folder for a file: the nearest ancestor (inside the workspace)
/// holding the highest-priority marker, else the workspace root.
pub fn root_for(spec: &ServerSpec, file: &Path, workspace: &Path) -> PathBuf {
    for marker in spec.root_markers {
        let mut dir = file.parent();
        while let Some(d) = dir {
            if !d.starts_with(workspace) {
                break;
            }
            if d.join(marker).exists() {
                return d.to_path_buf();
            }
            dir = d.parent();
        }
    }
    workspace.to_path_buf()
}

/// Folders searched for server binaries besides `PATH`. GUI launches often
/// miss shell-profile PATH entries (nvm, cargo, go), so check them directly.
fn extra_bin_dirs(root: &Path) -> Vec<PathBuf> {
    let mut dirs = vec![root.join("node_modules").join(".bin")];
    // Monorepos: the workspace root may hold node_modules for subprojects.
    if let Some(parent) = root.parent() {
        dirs.push(parent.join("node_modules").join(".bin"));
    }
    dirs.push(private_npm_prefix().join("node_modules").join(".bin"));
    dirs.push(data_dir().join("bin"));
    if let Some(home) = home_dir() {
        for rel in [
            ".cargo/bin",
            ".local/bin",
            "go/bin",
            ".local/go/bin",
            ".npm-global/bin",
            ".local/share/pnpm",
            ".bun/bin",
            ".volta/bin",
            ".yarn/bin",
            ".config/yarn/global/node_modules/.bin",
            ".dotnet/tools",
            ".local/share/gem/ruby/bin",
        ] {
            dirs.push(home.join(rel));
        }
        if let Ok(entries) = std::fs::read_dir(home.join(".nvm/versions/node")) {
            let mut versions: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
            versions.sort();
            dirs.extend(versions.into_iter().rev().map(|v| v.join("bin")));
        }
        if let Ok(gopath) = std::env::var("GOPATH") {
            dirs.push(PathBuf::from(gopath).join("bin"));
        }
    }
    dirs.extend(
        [
            "/usr/local/bin",
            "/opt/homebrew/bin",
            "/snap/bin",
            "/usr/local/go/bin",
        ]
        .into_iter()
        .map(PathBuf::from),
    );
    dirs
}

/// `PATH` for a server process: the app's own `PATH`, then the server's
/// folder and the well-known tool folders that exist. Servers run tools of
/// their own (gopls runs `go`, rust-analyzer runs `cargo`, npm servers need
/// `node`), and a GUI launch often lacks the shell profile that adds them.
pub fn child_path(program: &Path, root: &Path) -> Option<std::ffi::OsString> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    let extra = program
        .parent()
        .map(Path::to_path_buf)
        .into_iter()
        .chain(extra_bin_dirs(root));
    for dir in extra {
        if dir.is_dir() && !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
    std::env::join_paths(dirs).ok()
}

pub fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

/// Where scripts/install-language-servers.sh puts npm-based servers, so
/// they work without a global (sudo) npm install.
pub fn private_npm_prefix() -> PathBuf {
    data_dir().join("lsp")
}

pub fn data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("XDG_DATA_HOME") {
        return PathBuf::from(dir).join("oxide-code");
    }
    #[cfg(windows)]
    if let Some(dir) = std::env::var_os("LOCALAPPDATA") {
        return PathBuf::from(dir).join("oxide-code");
    }
    home_dir()
        .map(|h| h.join(".local").join("share").join("oxide-code"))
        .unwrap_or_else(|| std::env::temp_dir().join("oxide-code"))
}

fn find_executable(name: &str, root: &Path) -> Option<PathBuf> {
    let candidates = |dir: &Path| {
        let mut v = vec![dir.join(name)];
        if cfg!(windows) {
            v.push(dir.join(format!("{name}.cmd")));
            v.push(dir.join(format!("{name}.exe")));
        }
        v
    };
    let path_dirs = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect::<Vec<_>>())
        .unwrap_or_default();
    let mut dirs = extra_bin_dirs(root);
    // Project-local binaries first, then PATH, then well-known folders.
    let local = dirs.drain(..2).collect::<Vec<_>>();
    local
        .iter()
        .chain(path_dirs.iter())
        .chain(dirs.iter())
        .flat_map(|d| candidates(d))
        .find(|p| is_executable(p))
}

fn is_executable(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    true
}

/// Resolve the first installed command of a spec: (program, arguments).
pub fn resolve(spec: &ServerSpec, root: &Path) -> Option<(PathBuf, Vec<String>)> {
    // Override: OXIDE_LSP_<ID>="program arg …", e.g. OXIDE_LSP_GOPLS=~/bin/gopls.
    let var = format!(
        "OXIDE_LSP_{}",
        spec.id.to_ascii_uppercase().replace('-', "_")
    );
    if let Some(value) = std::env::var_os(&var) {
        let value = value.to_string_lossy().into_owned();
        let mut parts = value.split_whitespace().map(str::to_string);
        if let Some(program) = parts.next() {
            return Some((PathBuf::from(program), parts.collect()));
        }
    }
    for command in spec.commands {
        let (program, args) = command.split_first()?;
        if let Some(path) = find_executable(program, root) {
            let mut args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
            if spec.id == "jdtls" {
                // jdtls needs a per-project data folder outside the project.
                let hash = root
                    .to_string_lossy()
                    .bytes()
                    .fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
                        (h ^ b as u64).wrapping_mul(0x100_0000_01b3)
                    });
                let data = data_dir().join("jdtls").join(format!("{hash:016x}"));
                args.extend(["-data".to_string(), data.to_string_lossy().into_owned()]);
            }
            if spec.id == "dart" {
                args.push("--client-id=oxide-code".into());
            }
            return Some((path, args));
        }
    }
    None
}

/// TypeScript `lib` folder for servers that embed tsserver.
fn typescript_sdk(root: &Path) -> Option<PathBuf> {
    let mut candidates = vec![
        root.join("node_modules/typescript/lib"),
        private_npm_prefix().join("node_modules/typescript/lib"),
    ];
    if let Some(home) = home_dir() {
        candidates.push(home.join(".npm-global/lib/node_modules/typescript/lib"));
    }
    candidates.extend(
        [
            "/usr/local/lib/node_modules/typescript/lib",
            "/usr/lib/node_modules/typescript/lib",
        ]
        .into_iter()
        .map(PathBuf::from),
    );
    candidates
        .into_iter()
        .find(|p| p.join("tsserver.js").is_file())
}

pub fn initialization_options(spec: &ServerSpec, root: &Path) -> Value {
    let tsdk = typescript_sdk(root).map(|p| p.to_string_lossy().into_owned());
    match spec.id {
        "typescript" => {
            let mut options = json!({
                "hostInfo": "oxide-code",
                "preferences": {
                    "includeCompletionsForModuleExports": true,
                    "includeCompletionsForImportStatements": true,
                    "includeCompletionsWithInsertText": true,
                    "importModuleSpecifierPreference": "shortest",
                },
            });
            if let Some(sdk) = &tsdk {
                options["tsserver"] = json!({"path": format!("{sdk}/tsserver.js")});
            }
            options
        }
        "vue" => json!({"typescript": {"tsdk": tsdk}, "vue": {"hybridMode": false}}),
        "astro" => json!({"typescript": {"tsdk": tsdk}}),
        "html" | "css" | "json" => json!({"provideFormatter": true}),
        "php" => {
            let storage = data_dir().join("intelephense");
            json!({
                "storagePath": storage,
                "globalStoragePath": storage,
            })
        }
        _ => Value::Null,
    }
}

/// Answer for one `workspace/configuration` item.
pub fn configuration(spec: &ServerSpec, section: Option<&str>) -> Value {
    let yaml = json!({
        "validate": true,
        "hover": true,
        "completion": true,
        "format": {"enable": true},
        "schemaStore": {"enable": true},
        "keyOrdering": false,
    });
    let css = json!({"validate": true, "lint": {}});
    match (spec.id, section) {
        ("yaml", Some("yaml")) => yaml,
        ("yaml", None) => json!({"yaml": yaml}),
        ("yaml", Some("redhat.telemetry")) => json!({"enabled": false}),
        ("css", Some("css" | "scss" | "less")) => css,
        ("html", Some("html")) => json!({"validate": {"scripts": true, "styles": true}}),
        ("json", Some("json")) => json!({"validate": {"enable": true}, "format": {"enable": true}}),
        ("php", Some("intelephense")) => json!({
            "files": {"maxSize": 5_000_000},
            "telemetry": {"enabled": false},
        }),
        ("typescript", Some(s)) if s.starts_with("typescript") || s.starts_with("javascript") => {
            json!({})
        }
        ("lua", Some("Lua")) => json!({"telemetry": {"enable": false}}),
        _ => Value::Null,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_files_to_servers_and_language_ids() {
        let id = |p: &str| for_path(Path::new(p)).map(|(s, l)| (s.id, l));
        assert_eq!(id("/w/src/main.rs"), Some(("rust-analyzer", "rust")));
        assert_eq!(id("/w/App.tsx"), Some(("typescript", "typescriptreact")));
        assert_eq!(id("/w/a.jsx"), Some(("typescript", "javascriptreact")));
        assert_eq!(id("/w/a.mjs"), Some(("typescript", "javascript")));
        assert_eq!(id("/w/App.vue"), Some(("vue", "vue")));
        assert_eq!(id("/w/a.scss"), Some(("css", "scss")));
        assert_eq!(id("/w/tsconfig.json"), Some(("json", "jsonc")));
        assert_eq!(id("/w/app/Models/User.php"), Some(("php", "php")));
        assert_eq!(id("/w/views/a.blade.php"), Some(("html", "html")));
        assert_eq!(id("/w/main.go"), Some(("gopls", "go")));
        assert_eq!(id("/w/go.mod"), Some(("gopls", "go.mod")));
        assert_eq!(id("/w/docker-compose.yml"), Some(("yaml", "dockercompose")));
        assert_eq!(id("/w/.github/workflows/ci.yml"), Some(("yaml", "yaml")));
        assert_eq!(
            id("/w/chart/templates/_helpers.tpl"),
            Some(("helm", "helm"))
        );
        assert_eq!(id("/w/Dockerfile"), Some(("dockerfile", "dockerfile")));
        assert_eq!(id("/w/Makefile"), Some(("make", "make")));
        assert_eq!(id("/w/Main.java"), Some(("jdtls", "java")));
        assert_eq!(id("/w/Main.kt"), Some(("kotlin", "kotlin")));
        assert_eq!(id("/w/build.gradle.kts"), Some(("kotlin", "kotlin")));
        assert_eq!(id("/w/notes.txt"), None);
    }

    #[test]
    fn roots_follow_markers_inside_the_workspace() {
        let dir = std::env::temp_dir().join(format!("oxide-lsp-root-{}", std::process::id()));
        let module = dir.join("app/src/main/kotlin");
        std::fs::create_dir_all(&module).unwrap();
        std::fs::write(dir.join("settings.gradle.kts"), "").unwrap();
        std::fs::write(dir.join("app/build.gradle.kts"), "").unwrap();
        let file = module.join("Main.kt");
        // settings.gradle wins over the nearer module build file.
        assert_eq!(root_for(&KOTLIN, &file, &dir), dir);
        let crate_dir = dir.join("tools/cli");
        std::fs::create_dir_all(crate_dir.join("src")).unwrap();
        std::fs::write(crate_dir.join("Cargo.toml"), "").unwrap();
        assert_eq!(
            root_for(&RUST, &crate_dir.join("src/main.rs"), &dir),
            crate_dir
        );
        assert_eq!(root_for(&TYPESCRIPT, &crate_dir.join("x.ts"), &dir), dir);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
