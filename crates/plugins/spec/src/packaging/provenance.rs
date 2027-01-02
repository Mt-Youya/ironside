//! SLSA v1.0 in-toto Provenance Statement models and validation.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::PackagingError;

/// Canonical in-toto Statement v1 `_type` URI.
pub const IN_TOTO_STATEMENT_TYPE_V1: &str = "https://in-toto.io/Statement/v1";

/// Canonical SLSA Provenance v1.0 `predicateType` URI.
pub const SLSA_PROVENANCE_PREDICATE_TYPE_V1: &str = "https://slsa.dev/provenance/v1";

/// SLSA Build Track assurance level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum SlsaLevel {
    L0,
    L1,
    L2,
    L3,
}

/// Artifact subject bound to an in-toto statement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct SlsaSubject {
    pub name: String,
    pub digest: BTreeMap<String, String>,
}

/// SLSA v1.0 `buildDefinition` section.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SlsaBuildDefinition {
    pub build_type: String,
    #[serde(default)]
    pub external_parameters: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub internal_parameters: Option<Value>,
}

/// SLSA v1.0 builder identity inside `runDetails`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct SlsaBuilder {
    pub id: String,
}

/// SLSA v1.0 `runDetails` section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SlsaRunDetails {
    pub builder: SlsaBuilder,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invocation_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_on: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished_on: Option<String>,
}

/// SLSA v1.0 provenance predicate payload.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SlsaPredicate {
    pub build_definition: SlsaBuildDefinition,
    pub run_details: SlsaRunDetails,
}

/// Complete SLSA v1.0 in-toto Provenance Statement.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct SlsaProvenanceStatement {
    #[serde(rename = "_type")]
    pub statement_type: String,
    pub subject: Vec<SlsaSubject>,
    #[serde(rename = "predicateType")]
    pub predicate_type: String,
    pub predicate: SlsaPredicate,
}

impl SlsaProvenanceStatement {
    /// Creates a new SLSA v1.0 statement with canonical `_type` and `predicateType`.
    #[must_use]
    pub fn new(
        subject: Vec<SlsaSubject>,
        build_definition: SlsaBuildDefinition,
        run_details: SlsaRunDetails,
    ) -> Self {
        Self {
            statement_type: IN_TOTO_STATEMENT_TYPE_V1.to_string(),
            subject,
            predicate_type: SLSA_PROVENANCE_PREDICATE_TYPE_V1.to_string(),
            predicate: SlsaPredicate {
                build_definition,
                run_details,
            },
        }
    }
}

/// Validates structural invariants of an [`SlsaProvenanceStatement`].
pub fn validate_provenance(statement: &SlsaProvenanceStatement) -> Result<(), PackagingError> {
    if statement.statement_type != IN_TOTO_STATEMENT_TYPE_V1 {
        return Err(PackagingError::InvalidProvenance {
            reason: format!(
                "expected _type '{IN_TOTO_STATEMENT_TYPE_V1}', got '{}'",
                statement.statement_type
            ),
        });
    }
    if statement.predicate_type != SLSA_PROVENANCE_PREDICATE_TYPE_V1 {
        return Err(PackagingError::InvalidProvenance {
            reason: format!(
                "expected predicateType '{SLSA_PROVENANCE_PREDICATE_TYPE_V1}', got '{}'",
                statement.predicate_type
            ),
        });
    }
    if statement.subject.is_empty() {
        return Err(PackagingError::InvalidProvenance {
            reason: "provenance statement must include at least one subject".to_string(),
        });
    }
    for subject in &statement.subject {
        if subject.name.trim().is_empty() {
            return Err(PackagingError::InvalidProvenance {
                reason: "subject name must not be empty".to_string(),
            });
        }
        let Some(sha) = subject.digest.get("sha256") else {
            return Err(PackagingError::InvalidProvenance {
                reason: format!("subject '{}' is missing a sha256 digest", subject.name),
            });
        };
        if sha.len() != 64 || !sha.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
            return Err(PackagingError::InvalidProvenance {
                reason: format!(
                    "subject '{}' has invalid sha256 digest '{sha}'",
                    subject.name
                ),
            });
        }
    }
    if statement
        .predicate
        .build_definition
        .build_type
        .trim()
        .is_empty()
    {
        return Err(PackagingError::InvalidProvenance {
            reason: "buildDefinition.buildType must not be empty".to_string(),
        });
    }
    if statement.predicate.run_details.builder.id.trim().is_empty() {
        return Err(PackagingError::InvalidProvenance {
            reason: "runDetails.builder.id must not be empty".to_string(),
        });
    }
    Ok(())
}
