use crate::error::CompatibilityError;

use super::{ApiCompatibilityMatrix, ApiCompatibilityStatus, SupportedApiVersion};

#[test]
fn negotiates_active_version_over_deprecated() {
    let matrix = ApiCompatibilityMatrix::default_host_matrix();
    let status = matrix.negotiate(">=0.1.0, <0.3.0").expect("negotiate");
    assert_eq!(
        status,
        ApiCompatibilityStatus::Compatible {
            negotiated_version: "0.2.0".to_string()
        }
    );
    assert!(status.is_compatible());
    assert_eq!(status.negotiated_version(), Some("0.2.0"));
}

#[test]
fn reports_deprecation_for_legacy_api_requirement() {
    let matrix = ApiCompatibilityMatrix::default_host_matrix();
    let status = matrix.negotiate("^0.1.0").expect("negotiate");
    assert_eq!(
        status,
        ApiCompatibilityStatus::CompatibleWithDeprecation {
            negotiated_version: "0.1.0".to_string(),
            deprecated_since: "0.2.0".to_string(),
            sunset_version: Some("0.3.0".to_string()),
        }
    );
    assert!(status.is_compatible());
}

#[test]
fn reports_incompatible_when_no_host_version_matches() {
    let matrix = ApiCompatibilityMatrix::default_host_matrix();
    let status = matrix.negotiate("^1.0.0").expect("negotiate");
    assert!(matches!(
        status,
        ApiCompatibilityStatus::Incompatible { .. }
    ));
    assert!(!status.is_compatible());
    assert_eq!(status.negotiated_version(), None);
}

#[test]
fn rejects_invalid_host_version_or_req() {
    let err = ApiCompatibilityMatrix::new(vec![SupportedApiVersion::active("not-semver")])
        .expect_err("invalid host version");
    assert!(matches!(err, CompatibilityError::InvalidHostVersion { .. }));

    let matrix = ApiCompatibilityMatrix::default_host_matrix();
    let req_err = matrix.negotiate("???").expect_err("invalid req");
    assert!(matches!(
        req_err,
        CompatibilityError::InvalidVersionReq { .. }
    ));
}
