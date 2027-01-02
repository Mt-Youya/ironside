# `ironside-plugin-spec`

Zero-core-dependency source of truth for Ironside plugin contracts, WIT definitions, manifest validation, deterministic packaging, and supply-chain security metadata.

## Design Guarantees

- **Zero `ironside-*` internal dependencies**: Can be depended on by host runtimes, CLIs, registries, PDKs, and third-party tooling without pulling in the UI engine or kernel.
- **Canonical WIT contract**: Embeds `wit/ironside-plugin.wit` (`ironside:plugin@0.2.0`) via `WIT_CONTRACT_SOURCE` and `WIT_PACKAGE_VERSION`.
- **Optional JSON Schema export**: Enable `--features schema` to derive and export JSON Schema Draft 2020-12 definitions via `schemars`.

## Modules

- `manifest`: `PluginManifest`, runtime types, declarative `ActivationEvent`s, TOML parsing/serialization, and `validate_manifest`.
- `compatibility`: Multi-version host/plugin API compatibility matrix (`ApiCompatibilityMatrix`) with deprecation and sunset signaling.
- `packaging`: Pure-Rust FIPS 180-4 SHA-256, deterministic `.ispkg` bundle packing/unpacking, OCI Artifact v1.1 descriptors, SPDX 2.3 SBOM generation, and SLSA v1.0 in-toto provenance models.
- `supply_chain`: TUF metadata models with anti-rollback/expiration/threshold verification, federated registry index models, trust tiers, capability risk evaluation, and version revocation lists.
