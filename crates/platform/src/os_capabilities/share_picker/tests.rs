use std::path::Path;

use ironside_core::os_capabilities::{
    FilePickerRequest, MediaKind, OsCapabilityError, SaveFileRequest, ShareRequest,
};

use super::linux::build_linux_share_uri;
use super::{
    infer_mime_type, media_filter_spec, path_to_picked_item, pick_files, save_file, share,
};

#[test]
fn share_and_picker_validation_mime_and_linux_uri_formatting_work() {
    assert_eq!(
        share(&ShareRequest::default()),
        Err(OsCapabilityError::InvalidInput)
    );
    assert_eq!(
        share(&ShareRequest {
            url: Some("javascript:alert(1)".into()),
            ..Default::default()
        }),
        Err(OsCapabilityError::Denied)
    );
    assert_eq!(
        share(&ShareRequest {
            file_paths: vec!["/tmp/bad\0file".into()],
            ..Default::default()
        }),
        Err(OsCapabilityError::InvalidInput)
    );
    assert_eq!(
        pick_files(&FilePickerRequest {
            default_directory: Some("   ".into()),
            ..Default::default()
        }),
        Err(OsCapabilityError::InvalidInput)
    );
    assert_eq!(
        save_file(&SaveFileRequest {
            suggested_name: Some("out\0.txt".into()),
            ..Default::default()
        }),
        Err(OsCapabilityError::InvalidInput)
    );

    assert!(
        media_filter_spec(MediaKind::Image)
            .extensions
            .contains(&"png".to_string())
    );
    assert!(
        media_filter_spec(MediaKind::Video)
            .extensions
            .contains(&"mp4".to_string())
    );
    assert_eq!(
        infer_mime_type(Path::new("/tmp/photo.PNG")).as_deref(),
        Some("image/png")
    );
    assert_eq!(
        infer_mime_type(Path::new("/tmp/report.pdf")).as_deref(),
        Some("application/pdf")
    );
    assert_eq!(infer_mime_type(Path::new("/tmp/archive.unknown")), None);

    let item = path_to_picked_item(Path::new("/tmp/demo.json"));
    assert_eq!(item.display_name.as_deref(), Some("demo.json"));
    assert_eq!(item.mime_type.as_deref(), Some("application/json"));

    assert_eq!(
        build_linux_share_uri(&ShareRequest {
            url: Some("https://ironside.dev".into()),
            ..Default::default()
        })
        .as_deref(),
        Some("https://ironside.dev")
    );
    assert_eq!(
        build_linux_share_uri(&ShareRequest {
            file_paths: vec!["/tmp/my report.pdf".into()],
            ..Default::default()
        })
        .as_deref(),
        Some("file:///tmp/my%20report.pdf")
    );
    let mailto = build_linux_share_uri(&ShareRequest {
        title: Some("Release Notes".into()),
        text: Some("Hello world".into()),
        ..Default::default()
    })
    .expect("text share mailto uri");
    assert!(mailto.starts_with("mailto:?subject=Release%20Notes&body=Hello%20world"));
}
