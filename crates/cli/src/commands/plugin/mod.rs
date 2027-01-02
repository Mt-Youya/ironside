//! `is plugin` subcommand family: scaffold, validate, conformance-test, pack, audit, and list.

mod check;
mod pack;
mod scaffold;
#[cfg(test)]
mod tests;

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use ironside_plugin_spec::manifest::{PluginManifest, PluginRuntimeType};
use ironside_plugin_spec::packaging::IspkgBundle;
use ironside_plugins::discovery::{
    DiscoveryIndex, DiscoveryScanRoot, DiscoverySource, MANIFEST_FILE_NAME,
};
use ironside_protocol::cli::EXIT_USAGE_OR_CONTRACT;
use serde_json::json;

use crate::cli::args::PluginCommand;
use crate::cli::output::IoContext;

/// Loaded plugin input from either a directory/`ironside-plugin.toml` or an `.ispkg` archive.
pub(crate) struct LoadedPlugin {
    pub(crate) source_path: PathBuf,
    pub(crate) manifest: PluginManifest,
    pub(crate) bundle: Option<IspkgBundle>,
}

pub fn run<O: Write, E: Write>(ctx: &mut IoContext<'_, O, E>, action: PluginCommand) -> u8 {
    match action {
        PluginCommand::New { id, lang, dir } => scaffold::run_new(ctx, &id, lang, dir),
        PluginCommand::Check { path } => check::run_check(ctx, &path),
        PluginCommand::Test { path } => check::run_test(ctx, &path),
        PluginCommand::Pack { path, out } => pack::run_pack(ctx, &path, out),
        PluginCommand::Audit { path } => check::run_audit(ctx, &path),
        PluginCommand::List { dir } => run_list(ctx, dir),
    }
}

/// Resolves a plugin directory or manifest path to the concrete `ironside-plugin.toml` file.
pub(crate) fn resolve_manifest_path(path: &Path) -> Result<PathBuf, String> {
    if path.is_dir() {
        let candidate = path.join(MANIFEST_FILE_NAME);
        if candidate.is_file() {
            Ok(candidate)
        } else {
            Err(format!(
                "directory `{}` does not contain `{MANIFEST_FILE_NAME}`",
                path.display()
            ))
        }
    } else if path.is_file() {
        Ok(path.to_path_buf())
    } else {
        Err(format!("path `{}` does not exist", path.display()))
    }
}

/// Loads a [`PluginManifest`] from a directory, `ironside-plugin.toml`, or `.ispkg` bundle.
pub(crate) fn load_plugin_target(path: &Path) -> Result<LoadedPlugin, String> {
    if is_ispkg_path(path) {
        let raw =
            fs::read(path).map_err(|err| format!("failed to read `{}`: {err}", path.display()))?;
        let bundle = IspkgBundle::unpack(&raw)
            .map_err(|err| format!("failed to unpack `.ispkg` `{}`: {err}", path.display()))?;
        let manifest_bytes = bundle.files.get(MANIFEST_FILE_NAME).ok_or_else(|| {
            format!(
                "bundle `{}` does not contain `{MANIFEST_FILE_NAME}`",
                path.display()
            )
        })?;
        let manifest_raw = String::from_utf8(manifest_bytes.clone()).map_err(|err| {
            format!(
                "`{MANIFEST_FILE_NAME}` inside `{}` is not valid UTF-8: {err}",
                path.display()
            )
        })?;
        let manifest = PluginManifest::from_toml(&manifest_raw).map_err(|err| {
            format!(
                "failed to parse `{MANIFEST_FILE_NAME}` inside `{}`: {err}",
                path.display()
            )
        })?;
        return Ok(LoadedPlugin {
            source_path: path.to_path_buf(),
            manifest,
            bundle: Some(bundle),
        });
    }

    let manifest_path = resolve_manifest_path(path)?;
    let raw = fs::read_to_string(&manifest_path)
        .map_err(|err| format!("failed to read `{}`: {err}", manifest_path.display()))?;
    let manifest = PluginManifest::from_toml(&raw)
        .map_err(|err| format!("failed to parse `{}`: {err}", manifest_path.display()))?;
    Ok(LoadedPlugin {
        source_path: manifest_path,
        manifest,
        bundle: None,
    })
}

pub(crate) fn is_ispkg_path(path: &Path) -> bool {
    path.is_file()
        && path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("ispkg"))
}

pub(crate) const fn runtime_label(runtime: PluginRuntimeType) -> &'static str {
    match runtime {
        PluginRuntimeType::Wasm => "wasm",
        PluginRuntimeType::OutOfProcess => "out-of-process",
        PluginRuntimeType::Mcp => "mcp",
        PluginRuntimeType::Lsp => "lsp",
        PluginRuntimeType::OpenApi => "open-api",
        PluginRuntimeType::Static => "static",
        PluginRuntimeType::Native => "native",
    }
}

fn run_list<O: Write, E: Write>(ctx: &mut IoContext<'_, O, E>, dir: Option<PathBuf>) -> u8 {
    let root_dir = match dir {
        Some(path) => path,
        None => match std::env::current_dir() {
            Ok(cwd) => cwd,
            Err(err) => {
                return ctx.fail(
                    "plugin.list",
                    EXIT_USAGE_OR_CONTRACT,
                    "cwd_failed",
                    format!("failed to resolve current directory: {err}"),
                    None,
                    None,
                );
            }
        },
    };

    let roots = [DiscoveryScanRoot::new(
        &root_dir,
        DiscoverySource::Workspace,
    )];
    let index = match DiscoveryIndex::scan_roots(&roots) {
        Ok(index) => index,
        Err(err) => {
            return ctx.fail(
                "plugin.list",
                EXIT_USAGE_OR_CONTRACT,
                "discovery_failed",
                err.to_string(),
                Some("Ensure all `ironside-plugin.toml` manifests under the directory are valid TOML."),
                Some(json!({ "dir": root_dir.display().to_string() })),
            );
        }
    };

    let plugins: Vec<serde_json::Value> = index
        .plugins()
        .map(|entry| {
            json!({
                "id": entry.id(),
                "name": entry.manifest.plugin.name,
                "version": entry.version(),
                "runtime": runtime_label(entry.manifest.plugin.runtime),
                "license": entry.manifest.plugin.license,
                "source": entry.source.as_str(),
                "manifest_path": entry.manifest_path.display().to_string(),
            })
        })
        .collect();

    let shadowed_count: usize = index.all_shadowed().values().map(Vec::len).sum();
    let human = if plugins.is_empty() {
        format!("No plugins discovered under {}\n", root_dir.display())
    } else {
        let mut lines = Vec::with_capacity(plugins.len() + 1);
        lines.push(format!(
            "Discovered {} plugin(s) under {}:",
            plugins.len(),
            root_dir.display()
        ));
        for entry in index.plugins() {
            let license = entry.manifest.plugin.license.as_deref().unwrap_or("NONE");
            lines.push(format!(
                "  - {}@{} [{}] license={} source={}",
                entry.id(),
                entry.version(),
                runtime_label(entry.manifest.plugin.runtime),
                license,
                entry.source,
            ));
        }
        format!("{}\n", lines.join("\n"))
    };

    ctx.succeed(
        "plugin.list",
        json!({
            "dir": root_dir.display().to_string(),
            "count": plugins.len(),
            "shadowed_count": shadowed_count,
            "plugins": plugins,
        }),
        &human,
    )
}
