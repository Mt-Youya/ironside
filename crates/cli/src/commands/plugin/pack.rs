//! `is plugin pack` — deterministic `.ispkg` bundling with SPDX 2.3 SBOM and per-file SHA-256.

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use ironside_plugin_spec::manifest::{HostManifestContext, PluginManifest, validate_manifest};
use ironside_plugin_spec::packaging::{IspkgBundle, generate_minimal_sbom, sha256_hex};
use ironside_protocol::cli::{EXIT_INTERNAL, EXIT_USAGE_OR_CONTRACT};
use serde_json::json;

use crate::cli::output::IoContext;

use super::resolve_manifest_path;

const IGNORED_DIRS: &[&str] = &[".git", "target", "node_modules"];
const SBOM_FILE_NAME: &str = "sbom.spdx.json";

pub fn run_pack<O: Write, E: Write>(
    ctx: &mut IoContext<'_, O, E>,
    path: &Path,
    out: Option<PathBuf>,
) -> u8 {
    let manifest_path = match resolve_manifest_path(path) {
        Ok(p) => p,
        Err(err) => {
            return ctx.fail(
                "plugin.pack",
                EXIT_USAGE_OR_CONTRACT,
                "manifest_not_found",
                err,
                Some("Pass a plugin directory containing `ironside-plugin.toml`."),
                None,
            );
        }
    };

    let root_dir = manifest_path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));

    let raw_manifest = match fs::read_to_string(&manifest_path) {
        Ok(raw) => raw,
        Err(err) => {
            return ctx.fail(
                "plugin.pack",
                EXIT_USAGE_OR_CONTRACT,
                "read_failed",
                format!("failed to read `{}`: {err}", manifest_path.display()),
                None,
                None,
            );
        }
    };

    let manifest = match PluginManifest::from_toml(&raw_manifest) {
        Ok(m) => m,
        Err(err) => {
            return ctx.fail(
                "plugin.pack",
                EXIT_USAGE_OR_CONTRACT,
                "manifest_parse_failed",
                err.to_string(),
                None,
                None,
            );
        }
    };

    if let Err(err) = validate_manifest(&manifest, &HostManifestContext::default()) {
        return ctx.fail(
            "plugin.pack",
            EXIT_USAGE_OR_CONTRACT,
            "manifest_validation_failed",
            err.to_string(),
            Some("Run `is plugin check` to diagnose manifest validation errors before packing."),
            None,
        );
    }

    let out_path = out.unwrap_or_else(|| {
        PathBuf::from(format!(
            "{}-{}.ispkg",
            manifest.plugin.id, manifest.plugin.version
        ))
    });

    let mut files = BTreeMap::new();
    if let Err(err) = collect_plugin_files(&root_dir, &root_dir, &out_path, &mut files) {
        return ctx.fail(
            "plugin.pack",
            EXIT_INTERNAL,
            "collect_files_failed",
            format!(
                "failed to collect plugin files under `{}`: {err}",
                root_dir.display()
            ),
            None,
            None,
        );
    }

    // Generate deterministic SPDX 2.3 SBOM keyed on the source content root digest.
    let pre_bundle =
        match IspkgBundle::from_files(&manifest.plugin.id, &manifest.plugin.version, files.clone())
        {
            Ok(bundle) => bundle,
            Err(err) => {
                return ctx.fail(
                    "plugin.pack",
                    EXIT_USAGE_OR_CONTRACT,
                    "bundle_build_failed",
                    err.to_string(),
                    None,
                    None,
                );
            }
        };

    let sbom = generate_minimal_sbom(&manifest, &pre_bundle.manifest.root_sha256);
    let sbom_json = match sbom.to_json_pretty() {
        Ok(text) => text,
        Err(err) => {
            return ctx.fail(
                "plugin.pack",
                EXIT_INTERNAL,
                "sbom_serialize_failed",
                err.to_string(),
                None,
                None,
            );
        }
    };
    files.insert(
        SBOM_FILE_NAME.to_string(),
        format!("{sbom_json}\n").into_bytes(),
    );

    let bundle = match IspkgBundle::from_files(&manifest.plugin.id, &manifest.plugin.version, files)
    {
        Ok(bundle) => bundle,
        Err(err) => {
            return ctx.fail(
                "plugin.pack",
                EXIT_USAGE_OR_CONTRACT,
                "bundle_build_failed",
                err.to_string(),
                None,
                None,
            );
        }
    };

    let packed = match bundle.pack() {
        Ok(bytes) => bytes,
        Err(err) => {
            return ctx.fail(
                "plugin.pack",
                EXIT_INTERNAL,
                "pack_failed",
                err.to_string(),
                None,
                None,
            );
        }
    };

    if let Some(parent) = out_path.parent()
        && !parent.as_os_str().is_empty()
        && let Err(err) = fs::create_dir_all(parent)
    {
        return ctx.fail(
            "plugin.pack",
            EXIT_INTERNAL,
            "write_failed",
            format!(
                "failed to create output directory `{}`: {err}",
                parent.display()
            ),
            None,
            None,
        );
    }

    if let Err(err) = fs::write(&out_path, &packed) {
        return ctx.fail(
            "plugin.pack",
            EXIT_INTERNAL,
            "write_failed",
            format!("failed to write `{}`: {err}", out_path.display()),
            None,
            None,
        );
    }

    let bundle_sha256 = sha256_hex(&packed);
    let human = format!(
        "Packed {}@{} -> {} ({} bytes, {} files, root_sha256={}, sbom={SBOM_FILE_NAME})\n",
        manifest.plugin.id,
        manifest.plugin.version,
        out_path.display(),
        packed.len(),
        bundle.manifest.entries.len(),
        bundle.manifest.root_sha256,
    );

    ctx.succeed(
        "plugin.pack",
        json!({
            "plugin_id": manifest.plugin.id,
            "version": manifest.plugin.version,
            "out": out_path.display().to_string(),
            "bytes": packed.len(),
            "file_count": bundle.manifest.entries.len(),
            "root_sha256": bundle.manifest.root_sha256,
            "bundle_sha256": bundle_sha256,
            "sbom_file": SBOM_FILE_NAME,
            "entries": bundle.manifest.entries,
        }),
        &human,
    )
}

fn collect_plugin_files(
    root: &Path,
    current: &Path,
    out_path: &Path,
    out: &mut BTreeMap<String, Vec<u8>>,
) -> std::io::Result<()> {
    let mut entries: Vec<_> = fs::read_dir(current)?.collect::<Result<Vec<_>, _>>()?;
    entries.sort_by_key(|entry| entry.file_name());

    for entry in entries {
        let path = entry.path();
        let name = entry.file_name();
        let name_str = name.to_string_lossy();

        if path == out_path {
            continue;
        }
        if path.is_dir() {
            if IGNORED_DIRS.contains(&name_str.as_ref()) {
                continue;
            }
            collect_plugin_files(root, &path, out_path, out)?;
        } else if path.is_file() {
            if name_str == ".DS_Store" || name_str.ends_with(".ispkg") {
                continue;
            }
            let rel = path.strip_prefix(root).map_err(std::io::Error::other)?;
            let rel_posix = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/");
            out.insert(rel_posix, fs::read(&path)?);
        }
    }
    Ok(())
}
