//! Unit tests for deterministic dependency resolution, optional deps, API checks, and cycle detection.

use ironside_plugin_spec::compatibility::{ApiCompatibilityMatrix, ApiCompatibilityStatus};
use ironside_plugin_spec::manifest::{
    PluginDependency, PluginInfo, PluginManifest, PluginRuntimeType,
};

use super::{DependencyResolver, ResolutionError};

fn make_manifest(
    id: &str,
    version: &str,
    api_version: &str,
    dependencies: Vec<PluginDependency>,
) -> PluginManifest {
    PluginManifest {
        plugin: PluginInfo {
            id: id.to_string(),
            name: format!("Plugin {id}"),
            version: version.to_string(),
            api_version: api_version.to_string(),
            runtime: PluginRuntimeType::Wasm,
            entry: "plugin.wasm".to_string(),
            description: None,
            authors: Vec::new(),
            license: None,
            homepage: None,
            repository: None,
            targets: Vec::new(),
        },
        capabilities: Vec::new(),
        dependencies,
        contributions: Vec::new(),
        services: Vec::new(),
        storage: None,
        activation_events: Vec::new(),
        config_schema: None,
    }
}

fn dep(id: &str, version_req: &str, optional: bool) -> PluginDependency {
    PluginDependency {
        id: id.to_string(),
        version_req: version_req.to_string(),
        optional,
    }
}

#[test]
fn resolves_deterministic_topological_and_reverse_deactivation_order() {
    let matrix = ApiCompatibilityMatrix::default_host_matrix();
    let manifests = vec![
        make_manifest(
            "dev.ironside.app",
            "1.0.0",
            "^0.2.0",
            vec![
                dep("dev.ironside.ui", "^1.0.0", false),
                dep("dev.ironside.theme", "^2.0.0", true),
            ],
        ),
        make_manifest(
            "dev.ironside.ui",
            "1.2.0",
            "^0.2.0",
            vec![dep("dev.ironside.core", "^1.0.0", false)],
        ),
        make_manifest("dev.ironside.core", "1.4.0", "^0.1.0", vec![]),
    ];

    let plan = DependencyResolver::resolve(&manifests, &matrix).expect("resolve plan");
    assert_eq!(
        plan.activation_order,
        vec![
            "dev.ironside.core".to_string(),
            "dev.ironside.ui".to_string(),
            "dev.ironside.app".to_string(),
        ]
    );
    assert_eq!(
        plan.deactivation_order,
        vec![
            "dev.ironside.app".to_string(),
            "dev.ironside.ui".to_string(),
            "dev.ironside.core".to_string(),
        ]
    );
    assert_eq!(plan.skipped_optional.len(), 1);
    assert_eq!(plan.skipped_optional[0].dependency_id, "dev.ironside.theme");

    let core = plan
        .resolved_plugins
        .get("dev.ironside.core")
        .expect("core");
    assert!(matches!(
        core.api_status,
        ApiCompatibilityStatus::CompatibleWithDeprecation { .. }
    ));
}

#[test]
fn rejects_incompatible_host_api_version() {
    let matrix = ApiCompatibilityMatrix::default_host_matrix();
    let manifests = vec![make_manifest(
        "dev.ironside.future",
        "1.0.0",
        "^9.0.0",
        vec![],
    )];

    let err = DependencyResolver::resolve(&manifests, &matrix).unwrap_err();
    assert!(matches!(
        err,
        ResolutionError::IncompatibleApiVersion { plugin_id, .. } if plugin_id == "dev.ironside.future"
    ));
}

#[test]
fn rejects_missing_required_dependency_and_version_mismatch() {
    let matrix = ApiCompatibilityMatrix::default_host_matrix();
    let missing = vec![make_manifest(
        "dev.ironside.consumer",
        "1.0.0",
        "^0.2.0",
        vec![dep("dev.ironside.missing", "^1.0.0", false)],
    )];
    let err = DependencyResolver::resolve(&missing, &matrix).unwrap_err();
    assert!(matches!(
        err,
        ResolutionError::MissingDependency { dependency_id, .. } if dependency_id == "dev.ironside.missing"
    ));

    let mismatch = vec![
        make_manifest(
            "dev.ironside.consumer",
            "1.0.0",
            "^0.2.0",
            vec![dep("dev.ironside.provider", "^2.0.0", false)],
        ),
        make_manifest("dev.ironside.provider", "1.5.0", "^0.2.0", vec![]),
    ];
    let err = DependencyResolver::resolve(&mismatch, &matrix).unwrap_err();
    assert!(matches!(
        err,
        ResolutionError::IncompatibleDependencyVersion { dependency_id, .. } if dependency_id == "dev.ironside.provider"
    ));
}

#[test]
fn detects_circular_dependencies_with_cycle_path() {
    let matrix = ApiCompatibilityMatrix::default_host_matrix();
    let manifests = vec![
        make_manifest("a", "1.0.0", "^0.2.0", vec![dep("b", "^1.0.0", false)]),
        make_manifest("b", "1.0.0", "^0.2.0", vec![dep("c", "^1.0.0", false)]),
        make_manifest("c", "1.0.0", "^0.2.0", vec![dep("a", "^1.0.0", false)]),
    ];

    let err = DependencyResolver::resolve(&manifests, &matrix).unwrap_err();
    assert_eq!(
        err,
        ResolutionError::CircularDependency(vec![
            "a".to_string(),
            "b".to_string(),
            "c".to_string(),
            "a".to_string(),
        ])
    );
}
