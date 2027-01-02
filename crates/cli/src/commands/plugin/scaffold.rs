//! `is plugin new` — scaffold standalone zero-core-dependency plugin projects (`rust`, `ts`, `go`).

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use ironside_plugin_spec::WIT_PACKAGE_VERSION;
use ironside_plugin_spec::manifest::{
    ActivationEvent, PluginContribution, PluginInfo, PluginManifest, PluginRuntimeType,
    StorageSpec, is_valid_identifier,
};
use ironside_plugins::discovery::MANIFEST_FILE_NAME;
use ironside_protocol::cli::{EXIT_INTERNAL, EXIT_USAGE_OR_CONTRACT};
use serde_json::json;

use crate::cli::args::PluginLangArg;
use crate::cli::output::IoContext;

pub fn run_new<O: Write, E: Write>(
    ctx: &mut IoContext<'_, O, E>,
    id: &str,
    lang: PluginLangArg,
    dir: Option<PathBuf>,
) -> u8 {
    if !is_valid_identifier(id) {
        return ctx.fail(
            "plugin.new",
            EXIT_USAGE_OR_CONTRACT,
            "invalid_plugin_id",
            format!(
                "invalid plugin id `{id}`: expected reverse-DNS or dotted identifier `[a-zA-Z0-9][a-zA-Z0-9._-]*`"
            ),
            Some("Example: `is plugin new org.example.hello --lang rust`."),
            None,
        );
    }

    let base_dir = match dir {
        Some(path) => path,
        None => match std::env::current_dir() {
            Ok(cwd) => cwd,
            Err(err) => {
                return ctx.fail(
                    "plugin.new",
                    EXIT_INTERNAL,
                    "cwd_failed",
                    format!("failed to resolve current directory: {err}"),
                    None,
                    None,
                );
            }
        },
    };

    let target_dir = base_dir.join(id);
    if target_dir.exists() {
        return ctx.fail(
            "plugin.new",
            EXIT_USAGE_OR_CONTRACT,
            "target_exists",
            format!("target directory `{}` already exists", target_dir.display()),
            Some("Choose a different plugin ID or pass `--dir <empty-parent>`."),
            None,
        );
    }

    let files = match build_template_files(id, lang) {
        Ok(files) => files,
        Err(err) => {
            return ctx.fail(
                "plugin.new",
                EXIT_INTERNAL,
                "template_error",
                format!("failed to build plugin template: {err}"),
                None,
                None,
            );
        }
    };

    if let Err(err) = write_files(&target_dir, &files) {
        return ctx.fail(
            "plugin.new",
            EXIT_INTERNAL,
            "scaffold_write_failed",
            format!(
                "failed to write plugin files into `{}`: {err}",
                target_dir.display()
            ),
            None,
            None,
        );
    }

    let created: Vec<String> = files.iter().map(|(rel, _)| rel.clone()).collect();
    let human = format!(
        "Created Ironside {} plugin `{id}` at {}\n  Files:\n{}\n\nNext steps:\n  is plugin check {}\n  is plugin test {}\n",
        lang.as_str(),
        target_dir.display(),
        created
            .iter()
            .map(|f| format!("    - {f}"))
            .collect::<Vec<_>>()
            .join("\n"),
        target_dir.display(),
        target_dir.display(),
    );

    ctx.succeed(
        "plugin.new",
        json!({
            "id": id,
            "lang": lang.as_str(),
            "path": target_dir.display().to_string(),
            "files": created,
            "api_version": format!("^{WIT_PACKAGE_VERSION}"),
        }),
        &human,
    )
}

fn build_template_files(id: &str, lang: PluginLangArg) -> Result<Vec<(String, String)>, String> {
    let display_name = derive_display_name(id);
    let crate_slug = sanitize_package_slug(id);
    let manifest = PluginManifest {
        plugin: PluginInfo {
            id: id.to_string(),
            name: display_name.clone(),
            version: "0.1.0".to_string(),
            api_version: format!("^{WIT_PACKAGE_VERSION}"),
            runtime: PluginRuntimeType::Wasm,
            entry: "dist/plugin.wasm".to_string(),
            description: Some(format!(
                "Standalone zero-core-dependency Ironside {} plugin.",
                lang.as_str()
            )),
            authors: vec!["Plugin Author".to_string()],
            license: Some("Apache-2.0".to_string()),
            homepage: None,
            repository: None,
            targets: Vec::new(),
        },
        capabilities: vec!["semantic:read".to_string(), "storage:read".to_string()],
        dependencies: Vec::new(),
        contributions: vec![PluginContribution {
            extension_point: "workbench.command_palette".to_string(),
            id: format!("{id}.hello"),
            title: format!("{display_name}: Hello"),
            config: json!({ "category": display_name }),
        }],
        services: Vec::new(),
        storage: Some(StorageSpec {
            quota_bytes: 256 * 1024,
            persistent: true,
        }),
        activation_events: vec![ActivationEvent::OnStartup],
        config_schema: Some(json!({
            "type": "object",
            "properties": {
                "greeting": {
                    "type": "string",
                    "default": "Hello from Ironside"
                }
            }
        })),
    };

    let manifest_toml = manifest.to_toml().map_err(|err| err.to_string())?;
    let mut files = vec![(MANIFEST_FILE_NAME.to_string(), manifest_toml)];

    match lang {
        PluginLangArg::Rust => {
            files.push(("Cargo.toml".to_string(), rust_cargo_toml(&crate_slug)));
            files.push(("src/lib.rs".to_string(), rust_lib_rs(id)));
            files.push((
                "README.md".to_string(),
                plugin_readme(id, "Rust", "cargo build --target wasm32-wasip2 --release"),
            ));
        }
        PluginLangArg::Ts => {
            files.push(("package.json".to_string(), ts_package_json(&crate_slug)));
            files.push(("tsconfig.json".to_string(), ts_tsconfig_json()));
            files.push(("src/plugin.ts".to_string(), ts_plugin_ts(id)));
            files.push((
                "README.md".to_string(),
                plugin_readme(id, "TypeScript", "npm run build"),
            ));
        }
        PluginLangArg::Go => {
            files.push(("go.mod".to_string(), go_mod(&crate_slug)));
            files.push(("main.go".to_string(), go_main_go(id)));
            files.push((
                "README.md".to_string(),
                plugin_readme(
                    id,
                    "Go",
                    "tinygo build -target=wasip2 -o dist/plugin.wasm .",
                ),
            ));
        }
    }

    Ok(files)
}

fn write_files(root: &Path, files: &[(String, String)]) -> std::io::Result<()> {
    fs::create_dir_all(root)?;
    for (rel, content) in files {
        let dest = root.join(rel);
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(dest, content)?;
    }
    Ok(())
}

fn derive_display_name(id: &str) -> String {
    let tail = id.rsplit(['.', '-', '_']).next().unwrap_or(id);
    let mut chars = tail.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_ascii_uppercase(), chars.as_str()),
        None => id.to_string(),
    }
}

fn sanitize_package_slug(id: &str) -> String {
    let mut slug = String::with_capacity(id.len());
    for ch in id.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
        } else {
            slug.push('-');
        }
    }
    slug.trim_matches('-').to_string()
}

fn rust_cargo_toml(crate_slug: &str) -> String {
    format!(
        r#"[package]
name = "{crate_slug}"
version = "0.1.0"
edition = "2024"
license = "Apache-2.0"
description = "Standalone zero-core-dependency Ironside plugin"

[lib]
crate-type = ["cdylib", "rlib"]

[dependencies]
# Zero dependency on internal Ironside core crates.
# Bind directly against the WIT contract `ironside:plugin@{WIT_PACKAGE_VERSION}` or `ironside-pdk`.
"#
    )
}

fn rust_lib_rs(id: &str) -> String {
    format!(
        r#"//! Starter standalone Ironside plugin (`{id}`).
//!
//! Zero dependency on internal Ironside core crates; targets WIT `ironside:plugin@{WIT_PACKAGE_VERSION}`.

/// Guest lifecycle state kept across host callbacks.
#[derive(Debug, Default)]
pub struct PluginState {{
    pub active: bool,
}}

impl PluginState {{
    pub fn on_init(&mut self) -> Result<(), String> {{
        Ok(())
    }}

    pub fn on_activate(&mut self) -> Result<(), String> {{
        self.active = true;
        Ok(())
    }}

    pub fn on_deactivate(&mut self) -> Result<(), String> {{
        self.active = false;
        Ok(())
    }}
}}
"#
    )
}

fn ts_package_json(slug: &str) -> String {
    format!(
        r#"{{
  "name": "{slug}",
  "version": "0.1.0",
  "private": true,
  "type": "module",
  "license": "Apache-2.0",
  "scripts": {{
    "typecheck": "tsc --noEmit",
    "build": "tsc"
  }},
  "devDependencies": {{
    "typescript": "^5.8.0"
  }}
}}
"#
    )
}

fn ts_tsconfig_json() -> String {
    r#"{
  "compilerOptions": {
    "target": "ES2022",
    "module": "ESNext",
    "moduleResolution": "Bundler",
    "strict": true,
    "outDir": "dist"
  },
  "include": ["src"]
}
"#
    .to_string()
}

fn ts_plugin_ts(id: &str) -> String {
    format!(
        r#"// Starter standalone Ironside plugin (`{id}`) targeting `ironside:plugin@{WIT_PACKAGE_VERSION}`.

export interface PluginContext {{
  pluginId: string;
  hostApiVersion: string;
  grantedCapabilities: string[];
}}

let active = false;

export const lifecycle = {{
  onInit(_ctx: PluginContext): void {{
    active = false;
  }},
  onActivate(): void {{
    active = true;
  }},
  onDeactivate(): void {{
    active = false;
  }},
  onUnload(): void {{
    active = false;
  }},
}};

export function isActive(): boolean {{
  return active;
}}
"#
    )
}

fn go_mod(slug: &str) -> String {
    format!("module example.com/{slug}\n\ngo 1.24\n")
}

fn go_main_go(id: &str) -> String {
    format!(
        r#"// Package main implements the starter Ironside plugin `{id}` for TinyGo WASI Preview 2.
package main

type Plugin struct {{
	Active bool
}}

var instance = &Plugin{{}}

func (p *Plugin) OnInit() error {{
	p.Active = false
	return nil
}}

func (p *Plugin) OnActivate() error {{
	p.Active = true
	return nil
}}

func (p *Plugin) OnDeactivate() error {{
	p.Active = false
	return nil
}}

func main() {{
	_ = instance
}}
"#
    )
}

fn plugin_readme(id: &str, lang: &str, build_cmd: &str) -> String {
    format!(
        r#"# {id}

Standalone zero-core-dependency Ironside plugin ({lang}, WIT `ironside:plugin@{WIT_PACKAGE_VERSION}`).

## Quick Commands

```bash
is plugin check .
is plugin test .
is plugin audit .
{build_cmd}
is plugin pack .
```
"#
    )
}
