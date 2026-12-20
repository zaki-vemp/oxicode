//! Model, reasoning effort, and execution mode options per coding agent.
//!
//! ACP agents (`agy acp`, `opencode acp`, etc.) advertise live `configOptions`
//! (with fallback to legacy `models` / `modes` arrays) from `session/new`.
//! Direct CLI bridges (`claude`, `codex`) expose curated or locally-cached
//! option lists that map directly to CLI flags.

use std::path::Path;

use serde_json::Value;

/// Which category of agent configuration an option belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OptionCategory {
    Model,
    Effort,
    Mode,
}

impl OptionCategory {
    pub fn label(self) -> &'static str {
        match self {
            Self::Model => "model",
            Self::Effort => "thinking effort",
            Self::Mode => "mode",
        }
    }
}

/// One selectable value inside a category.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OptionItem {
    pub value: String,
    pub name: String,
    pub description: Option<String>,
    /// Optional provider grouping (for example OpenCode `"OpenCode Go"`).
    pub group: Option<String>,
}

/// How changes to a category are applied to the underlying agent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OptionSetter {
    /// ACP `session/set_config_option` with the given `configId`.
    ConfigOption(String),
    /// Legacy ACP `session/set_model`.
    SetModel,
    /// Legacy ACP `session/set_mode`.
    SetMode,
    /// Passed as CLI flags on the next turn.
    CliFlag,
}

/// Available items, current selection, and setter for one category.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CategoryOptions {
    pub items: Vec<OptionItem>,
    pub current: Option<String>,
    pub setter: OptionSetter,
}

impl CategoryOptions {
    /// Return the display name for `value`, falling back to the raw value.
    pub fn display_name(&self, value: &str) -> String {
        self.items
            .iter()
            .find(|item| item.value == value)
            .map(|item| item.name.clone())
            .unwrap_or_else(|| value.to_string())
    }
}

/// Options exposed by one coding agent.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AgentOptions {
    pub model: Option<CategoryOptions>,
    pub effort: Option<CategoryOptions>,
    pub mode: Option<CategoryOptions>,
}

impl AgentOptions {
    pub fn category(&self, cat: OptionCategory) -> Option<&CategoryOptions> {
        match cat {
            OptionCategory::Model => self.model.as_ref(),
            OptionCategory::Effort => self.effort.as_ref(),
            OptionCategory::Mode => self.mode.as_ref(),
        }
    }

    pub fn category_mut(&mut self, cat: OptionCategory) -> &mut Option<CategoryOptions> {
        match cat {
            OptionCategory::Model => &mut self.model,
            OptionCategory::Effort => &mut self.effort,
            OptionCategory::Mode => &mut self.mode,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.model.as_ref().is_none_or(|c| c.items.is_empty())
            && self.effort.as_ref().is_none_or(|c| c.items.is_empty())
            && self.mode.as_ref().is_none_or(|c| c.items.is_empty())
    }
}

/// Parse ACP `session/new` or `session/set_config_option` / `config_option_update` payload.
///
/// Prefers `configOptions` (standard ACP v1 shape). Any category still absent
/// is filled from legacy `models` / `modes` fallback fields when present.
pub fn parse_acp_session_options(result: &Value) -> AgentOptions {
    let mut opts = AgentOptions::default();

    if let Some(arr) = result.get("configOptions").and_then(Value::as_array) {
        for entry in arr {
            if entry
                .get("type")
                .and_then(Value::as_str)
                .is_some_and(|t| t != "select")
            {
                continue;
            }
            let id = entry
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let category_key = entry
                .get("category")
                .and_then(Value::as_str)
                .unwrap_or(id.as_str());
            let category = match category_key.trim().to_ascii_lowercase().as_str() {
                "model" => OptionCategory::Model,
                "thought_level" | "effort" | "reasoning_effort" => OptionCategory::Effort,
                "mode" => OptionCategory::Mode,
                _ => match id.trim().to_ascii_lowercase().as_str() {
                    "model" => OptionCategory::Model,
                    "thought_level" | "effort" | "reasoning_effort" => OptionCategory::Effort,
                    "mode" => OptionCategory::Mode,
                    _ => continue,
                },
            };

            let current = entry
                .get("currentValue")
                .and_then(Value::as_str)
                .map(str::to_string);
            let mut items = Vec::new();
            if let Some(raw_opts) = entry.get("options").and_then(Value::as_array) {
                for raw in raw_opts {
                    // ACP select options may be flat `{value, name, description}` or grouped `{group, options: [...]}`.
                    if let Some(nested) = raw.get("options").and_then(Value::as_array) {
                        let group_name = raw
                            .get("name")
                            .or_else(|| raw.get("group"))
                            .and_then(Value::as_str)
                            .map(str::to_string);
                        for inner in nested {
                            if let Some(item) =
                                parse_select_item(inner, category, group_name.as_deref())
                            {
                                items.push(item);
                            }
                        }
                    } else if let Some(item) = parse_select_item(raw, category, None) {
                        items.push(item);
                    }
                }
            }
            if !items.is_empty() && !id.is_empty() {
                *opts.category_mut(category) = Some(CategoryOptions {
                    items,
                    current,
                    setter: OptionSetter::ConfigOption(id),
                });
            }
        }
    }

    // Legacy fallback: `models.availableModels` / `models.currentModelId`.
    if opts.model.is_none() {
        if let Some(models_obj) = result.get("models") {
            let current = models_obj
                .get("currentModelId")
                .and_then(Value::as_str)
                .map(str::to_string);
            let items: Vec<OptionItem> = models_obj
                .get("availableModels")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|raw| {
                            let value = raw
                                .get("modelId")
                                .or_else(|| raw.get("id"))
                                .and_then(Value::as_str)?
                                .to_string();
                            let raw_name = raw
                                .get("name")
                                .and_then(Value::as_str)
                                .unwrap_or(&value)
                                .to_string();
                            let description = raw
                                .get("description")
                                .and_then(Value::as_str)
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                                .map(str::to_string);
                            Some(build_option_item(
                                value,
                                raw_name,
                                description,
                                OptionCategory::Model,
                                None,
                            ))
                        })
                        .collect()
                })
                .unwrap_or_default();
            if !items.is_empty() {
                opts.model = Some(CategoryOptions {
                    items,
                    current,
                    setter: OptionSetter::SetModel,
                });
            }
        }
    }

    // Legacy fallback: `modes.availableModes` / `modes.currentModeId`.
    if opts.mode.is_none() {
        if let Some(modes_obj) = result.get("modes") {
            let current = modes_obj
                .get("currentModeId")
                .and_then(Value::as_str)
                .map(str::to_string);
            let items: Vec<OptionItem> = modes_obj
                .get("availableModes")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|raw| {
                            let value = raw
                                .get("id")
                                .or_else(|| raw.get("modeId"))
                                .and_then(Value::as_str)?
                                .to_string();
                            let raw_name = raw
                                .get("name")
                                .and_then(Value::as_str)
                                .unwrap_or(&value)
                                .to_string();
                            let description = raw
                                .get("description")
                                .and_then(Value::as_str)
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                                .map(str::to_string);
                            Some(OptionItem {
                                value,
                                name: raw_name,
                                description,
                                group: None,
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            if !items.is_empty() {
                opts.mode = Some(CategoryOptions {
                    items,
                    current,
                    setter: OptionSetter::SetMode,
                });
            }
        }
    }

    opts
}

fn parse_select_item(
    raw: &Value,
    category: OptionCategory,
    explicit_group: Option<&str>,
) -> Option<OptionItem> {
    let value = raw.get("value").and_then(Value::as_str)?.to_string();
    let raw_name = raw
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or(&value)
        .to_string();
    let description = raw
        .get("description")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    Some(build_option_item(
        value,
        raw_name,
        description,
        category,
        explicit_group,
    ))
}

fn build_option_item(
    value: String,
    raw_name: String,
    description: Option<String>,
    category: OptionCategory,
    explicit_group: Option<&str>,
) -> OptionItem {
    let mut group = explicit_group.map(str::to_string);
    let mut name = raw_name;
    if category == OptionCategory::Model && value.contains('/') {
        let val_prefix = value.split('/').next().unwrap_or("");
        if let Some((prefix, rest)) = name.split_once('/') {
            let trimmed_prefix = prefix.trim();
            let trimmed_rest = rest.trim();
            if group.is_none() && !trimmed_prefix.is_empty() {
                group = Some(trimmed_prefix.to_string());
            }
            if !trimmed_rest.is_empty() {
                name = trimmed_rest.to_string();
            }
        } else if group.is_none() && !val_prefix.is_empty() {
            group = Some(val_prefix.to_string());
        }
    }
    OptionItem {
        value,
        name,
        description,
        group,
    }
}

/// Static CLI options for Claude Code when running without an ACP adapter.
pub fn claude_static_options() -> AgentOptions {
    AgentOptions {
        model: Some(CategoryOptions {
            items: vec![
                OptionItem {
                    value: String::new(),
                    name: "Default".into(),
                    description: Some("Use Claude CLI default model".into()),
                    group: None,
                },
                OptionItem {
                    value: "opus".into(),
                    name: "Opus".into(),
                    description: Some("Most capable model for complex tasks".into()),
                    group: None,
                },
                OptionItem {
                    value: "sonnet".into(),
                    name: "Sonnet".into(),
                    description: Some("Balanced speed and quality".into()),
                    group: None,
                },
                OptionItem {
                    value: "fable".into(),
                    name: "Fable".into(),
                    description: Some("Fastest model for quick edits".into()),
                    group: None,
                },
            ],
            current: Some(String::new()),
            setter: OptionSetter::CliFlag,
        }),
        effort: Some(CategoryOptions {
            items: vec![
                OptionItem {
                    value: String::new(),
                    name: "Default".into(),
                    description: None,
                    group: None,
                },
                OptionItem {
                    value: "low".into(),
                    name: "Low".into(),
                    description: None,
                    group: None,
                },
                OptionItem {
                    value: "medium".into(),
                    name: "Medium".into(),
                    description: None,
                    group: None,
                },
                OptionItem {
                    value: "high".into(),
                    name: "High".into(),
                    description: None,
                    group: None,
                },
                OptionItem {
                    value: "xhigh".into(),
                    name: "Extra high".into(),
                    description: None,
                    group: None,
                },
                OptionItem {
                    value: "max".into(),
                    name: "Max".into(),
                    description: None,
                    group: None,
                },
            ],
            current: Some(String::new()),
            setter: OptionSetter::CliFlag,
        }),
        mode: Some(CategoryOptions {
            items: vec![
                OptionItem {
                    value: "acceptEdits".into(),
                    name: "Accept edits".into(),
                    description: Some("Edit files without asking".into()),
                    group: None,
                },
                OptionItem {
                    value: "auto".into(),
                    name: "Auto".into(),
                    description: Some("Edits and safe commands run automatically".into()),
                    group: None,
                },
                OptionItem {
                    value: "plan".into(),
                    name: "Plan".into(),
                    description: Some("Read-only planning, no edits".into()),
                    group: None,
                },
                OptionItem {
                    value: "manual".into(),
                    name: "Ask first".into(),
                    description: Some("Anything that needs approval is denied in CLI mode".into()),
                    group: None,
                },
                OptionItem {
                    value: "bypassPermissions".into(),
                    name: "Bypass permissions".into(),
                    description: Some("Skip every permission check".into()),
                    group: None,
                },
            ],
            current: Some("acceptEdits".into()),
            setter: OptionSetter::CliFlag,
        }),
    }
}

/// Static + locally cached CLI options for Codex (`~/.codex/config.toml` and `models_cache.json`).
pub fn codex_static_options(codex_home: &Path) -> AgentOptions {
    let (cfg_model, _cfg_effort) = read_codex_config(codex_home);
    let cached = read_codex_models_cache(codex_home);

    let default_label = match cfg_model.as_deref().filter(|s| !s.is_empty()) {
        Some(m) => format!("Default ({m})"),
        None => "Default".into(),
    };
    let mut model_items = vec![OptionItem {
        value: String::new(),
        name: default_label,
        description: Some("Use model from ~/.codex/config.toml".into()),
        group: None,
    }];
    for m in &cached {
        model_items.push(OptionItem {
            value: m.slug.clone(),
            name: m.display_name.clone(),
            description: m.description.clone(),
            group: None,
        });
    }

    let effort_items = build_codex_effort_items(&cached, cfg_model.as_deref().unwrap_or(""));

    AgentOptions {
        model: Some(CategoryOptions {
            items: model_items,
            current: Some(String::new()),
            setter: OptionSetter::CliFlag,
        }),
        effort: Some(CategoryOptions {
            items: effort_items,
            current: Some(String::new()),
            setter: OptionSetter::CliFlag,
        }),
        mode: Some(CategoryOptions {
            items: vec![
                OptionItem {
                    value: "read-only".into(),
                    name: "Read only".into(),
                    description: Some("Agent can read but not write".into()),
                    group: None,
                },
                OptionItem {
                    value: "workspace-write".into(),
                    name: "Auto".into(),
                    description: Some("Edit files inside the workspace".into()),
                    group: None,
                },
                OptionItem {
                    value: "full-access".into(),
                    name: "Full access".into(),
                    description: Some("No sandbox and no approvals".into()),
                    group: None,
                },
            ],
            current: Some("workspace-write".into()),
            setter: OptionSetter::CliFlag,
        }),
    }
}

/// Return Codex reasoning effort items for `model_slug` (falling back to config default / standard levels).
pub fn codex_efforts_for(codex_home: &Path, model_slug: &str) -> Vec<OptionItem> {
    let (cfg_model, _) = read_codex_config(codex_home);
    let cached = read_codex_models_cache(codex_home);
    let effective_slug = if model_slug.is_empty() {
        cfg_model.as_deref().unwrap_or("")
    } else {
        model_slug
    };
    build_codex_effort_items(&cached, effective_slug)
}

struct CachedCodexModel {
    slug: String,
    display_name: String,
    description: Option<String>,
    efforts: Vec<(String, Option<String>)>,
}

fn build_codex_effort_items(cached: &[CachedCodexModel], slug: &str) -> Vec<OptionItem> {
    let mut items = vec![OptionItem {
        value: String::new(),
        name: "Default".into(),
        description: None,
        group: None,
    }];
    let matched = cached
        .iter()
        .find(|m| !slug.is_empty() && m.slug == slug)
        .filter(|m| !m.efforts.is_empty());
    if let Some(model) = matched {
        for (effort, desc) in &model.efforts {
            items.push(OptionItem {
                value: effort.clone(),
                name: effort_display_name(effort),
                description: desc.clone(),
                group: None,
            });
        }
    } else {
        for effort in ["low", "medium", "high", "xhigh"] {
            items.push(OptionItem {
                value: effort.into(),
                name: effort_display_name(effort),
                description: None,
                group: None,
            });
        }
    }
    items
}

fn effort_display_name(raw: &str) -> String {
    match raw {
        "none" => "None".into(),
        "minimal" => "Minimal".into(),
        "low" => "Low".into(),
        "medium" => "Medium".into(),
        "high" => "High".into(),
        "xhigh" => "Extra high".into(),
        "max" => "Max".into(),
        other => {
            let mut chars = other.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        }
    }
}

fn read_codex_config(codex_home: &Path) -> (Option<String>, Option<String>) {
    let Ok(text) = std::fs::read_to_string(codex_home.join("config.toml")) else {
        return (None, None);
    };
    let mut model = None;
    let mut effort = None;
    let mut in_table = false;
    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            in_table = true;
            continue;
        }
        if in_table {
            continue;
        }
        if let Some((key, val)) = line.split_once('=') {
            let key = key.trim();
            let parsed = parse_toml_string(val.trim());
            match key {
                "model" => model = parsed,
                "model_reasoning_effort" => effort = parsed,
                _ => {}
            }
        }
    }
    (model, effort)
}

fn parse_toml_string(raw: &str) -> Option<String> {
    let stripped = raw.split('#').next().unwrap_or(raw).trim();
    if let Some(inner) = stripped.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
        return Some(inner.to_string());
    }
    if let Some(inner) = stripped
        .strip_prefix('\'')
        .and_then(|s| s.strip_suffix('\''))
    {
        return Some(inner.to_string());
    }
    None
}

fn read_codex_models_cache(codex_home: &Path) -> Vec<CachedCodexModel> {
    let Ok(text) = std::fs::read_to_string(codex_home.join("models_cache.json")) else {
        return Vec::new();
    };
    let Ok(root) = serde_json::from_str::<Value>(&text) else {
        return Vec::new();
    };
    let Some(arr) = root.get("models").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in arr {
        if entry.get("visibility").and_then(Value::as_str) != Some("list") {
            continue;
        }
        let Some(slug) = entry.get("slug").and_then(Value::as_str) else {
            continue;
        };
        let display_name = entry
            .get("display_name")
            .and_then(Value::as_str)
            .unwrap_or(slug)
            .to_string();
        let description = entry
            .get("description")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let efforts = entry
            .get("supported_reasoning_levels")
            .and_then(Value::as_array)
            .map(|levels| {
                levels
                    .iter()
                    .filter_map(|lvl| {
                        let effort = lvl.get("effort").and_then(Value::as_str)?.to_string();
                        let desc = lvl
                            .get("description")
                            .and_then(Value::as_str)
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(str::to_string);
                        Some((effort, desc))
                    })
                    .collect()
            })
            .unwrap_or_default();
        out.push(CachedCodexModel {
            slug: slug.to_string(),
            display_name,
            description,
            efforts,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_agy_config_options() {
        let payload = json!({
            "sessionId": "s1",
            "configOptions": [
                {
                    "id": "model",
                    "category": "model",
                    "type": "select",
                    "currentValue": "gemini-4-neon",
                    "options": [
                        { "value": "gemini-4-neon", "name": "Gemini Neon" },
                        { "value": "claude-opus-5-5", "name": "Claude Opus" }
                    ]
                },
                {
                    "id": "thought_level",
                    "category": "thought_level",
                    "type": "select",
                    "currentValue": "high",
                    "options": [
                        { "value": "low", "name": "Low" },
                        { "value": "medium", "name": "Medium" },
                        { "value": "high", "name": "High" },
                        { "value": "xhigh", "name": "Extra" }
                    ]
                },
                {
                    "id": "mode",
                    "category": "mode",
                    "type": "select",
                    "currentValue": "default",
                    "options": [
                        { "value": "default", "name": "Default", "description": "Ask before edits" },
                        { "value": "plan", "name": "Plan", "description": "Read-only planning" }
                    ]
                }
            ]
        });

        let opts = parse_acp_session_options(&payload);
        let model = opts.model.unwrap();
        assert_eq!(model.current.as_deref(), Some("gemini-4-neon"));
        assert_eq!(model.setter, OptionSetter::ConfigOption("model".into()));
        assert_eq!(model.items.len(), 2);

        let effort = opts.effort.unwrap();
        assert_eq!(effort.current.as_deref(), Some("high"));
        assert_eq!(effort.items.len(), 4);

        let mode = opts.mode.unwrap();
        assert_eq!(mode.current.as_deref(), Some("default"));
        assert_eq!(
            mode.items[1].description.as_deref(),
            Some("Read-only planning")
        );
    }

    #[test]
    fn groups_opencode_models_and_strips_provider_prefix() {
        let payload = json!({
            "configOptions": [
                {
                    "id": "model",
                    "category": "model",
                    "type": "select",
                    "currentValue": "opencode-go/kimi-k3",
                    "options": [
                        { "value": "opencode-go/kimi-k3", "name": "OpenCode Go/Kimi K3" },
                        { "value": "anthropic/claude-sonnet", "name": "Anthropic/Claude Sonnet" }
                    ]
                }
            ]
        });

        let opts = parse_acp_session_options(&payload);
        let items = opts.model.unwrap().items;
        assert_eq!(items[0].group.as_deref(), Some("OpenCode Go"));
        assert_eq!(items[0].name, "Kimi K3");
        assert_eq!(items[1].group.as_deref(), Some("Anthropic"));
        assert_eq!(items[1].name, "Claude Sonnet");
    }

    #[test]
    fn falls_back_to_legacy_models_and_modes() {
        let payload = json!({
            "models": {
                "currentModelId": "m1",
                "availableModels": [
                    { "modelId": "m1", "name": "Model One" }
                ]
            },
            "modes": {
                "currentModeId": "edit",
                "availableModes": [
                    { "id": "edit", "name": "Edit", "description": "Direct edits" }
                ]
            }
        });

        let opts = parse_acp_session_options(&payload);
        let model = opts.model.unwrap();
        assert_eq!(model.setter, OptionSetter::SetModel);
        assert_eq!(model.current.as_deref(), Some("m1"));
        let mode = opts.mode.unwrap();
        assert_eq!(mode.setter, OptionSetter::SetMode);
        assert_eq!(mode.items[0].description.as_deref(), Some("Direct edits"));
    }

    #[test]
    fn reads_codex_config_and_visible_cached_models() {
        let dir = std::env::temp_dir().join(format!("oxide-codex-opts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("config.toml"),
            "model = \"gpt-6-luna\"\nmodel_reasoning_effort = \"high\"\n[features]\nmodel = \"ignored\"\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("models_cache.json"),
            r#"{
                "models": [
                    {
                        "slug": "gpt-6-luna",
                        "display_name": "GPT-6 Luna",
                        "visibility": "list",
                        "supported_reasoning_levels": [
                            {"effort": "low", "description": "Fast"},
                            {"effort": "high", "description": "Deep"}
                        ]
                    },
                    {
                        "slug": "internal-hidden",
                        "display_name": "Hidden",
                        "visibility": "hide",
                        "supported_reasoning_levels": []
                    }
                ]
            }"#,
        )
        .unwrap();

        let opts = codex_static_options(&dir);
        let model = opts.model.unwrap();
        assert_eq!(model.items[0].name, "Default (gpt-6-luna)");
        assert_eq!(model.items.len(), 2);
        assert_eq!(model.items[1].value, "gpt-6-luna");

        let effort = opts.effort.unwrap();
        assert_eq!(effort.items.len(), 3);
        assert_eq!(effort.items[1].value, "low");
        assert_eq!(effort.items[2].name, "High");

        let custom_efforts = codex_efforts_for(&dir, "unknown-model");
        assert_eq!(custom_efforts.len(), 5);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
