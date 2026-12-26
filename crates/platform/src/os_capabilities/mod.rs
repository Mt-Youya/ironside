//! Zero-subprocess native desktop OS capabilities host covering all 8 ADR-0035 domains.

pub mod biometrics;
pub mod clipboard;
pub mod deeplink;
pub mod device_state;
pub mod notifications;
pub mod permissions;
pub mod security;
pub mod share_picker;

#[cfg(test)]
mod tests;

use ironside_core::os_capabilities::{
    BiometricAuthRequest, BiometricAuthResult, BiometricAvailability, ClipboardFormat,
    ClipboardPayload, DeepLinkRecord, DeviceStateSnapshot, FilePickerRequest, MediaPickerRequest,
    OsCapabilityHost, OsCapabilityResult, OsNotificationReceipt, OsNotificationRequest,
    OsPermission, PermissionRequest, PermissionStatus, PickedItem, PushTokenResponse,
    SaveFileRequest, SchemeRegistrationRequest, SecureStorageEntry, SecureStorageKey, ShareRequest,
    ShareResult,
};

pub use deeplink::{InboundDeepLinkQueue, push_inbound_deep_link};
pub use device_state::DeviceStateWatcher;

/// Native desktop implementation of [`OsCapabilityHost`] using zero-subprocess OS APIs across
/// macOS, Windows, and Linux for all 8 ADR-0035 domains.
#[derive(Debug, Clone)]
pub struct DesktopOsCapabilityHost {
    allowed_deep_link_schemes: Vec<String>,
    inbound_deep_links: InboundDeepLinkQueue,
}

impl Default for DesktopOsCapabilityHost {
    fn default() -> Self {
        Self::new()
    }
}

impl DesktopOsCapabilityHost {
    pub fn new() -> Self {
        Self {
            allowed_deep_link_schemes: vec!["ironside".to_string(), "https".to_string()],
            inbound_deep_links: InboundDeepLinkQueue::new(),
        }
    }

    pub fn with_allowed_deep_link_schemes(
        mut self,
        schemes: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        self.allowed_deep_link_schemes = schemes.into_iter().map(Into::into).collect();
        self
    }

    /// Validates and enqueues a runtime inbound deep-link / universal-link URI for subsequent
    /// consumption via [`OsCapabilityHost::deeplink_initial_links`].
    pub fn enqueue_inbound_deep_link(&self, raw_url: &str) -> OsCapabilityResult<DeepLinkRecord> {
        self.inbound_deep_links
            .push_raw(raw_url, &self.allowed_deep_link_schemes)
    }

    /// Returns a non-destructive snapshot of currently queued inbound deep-link records.
    pub fn pending_inbound_deep_links(&self) -> Vec<DeepLinkRecord> {
        self.inbound_deep_links.snapshot()
    }

    /// Creates a [`DeviceStateWatcher`] initialized from the current host OS device snapshot.
    pub fn device_state_watcher(&self) -> DeviceStateWatcher {
        DeviceStateWatcher::new()
    }
}

impl OsCapabilityHost for DesktopOsCapabilityHost {
    fn secure_storage_get(&self, key: &SecureStorageKey) -> OsCapabilityResult<Option<Vec<u8>>> {
        security::secure_storage_get(key)
    }

    fn secure_storage_set(&self, entry: &SecureStorageEntry) -> OsCapabilityResult<()> {
        security::secure_storage_set(entry)
    }

    fn secure_storage_delete(&self, key: &SecureStorageKey) -> OsCapabilityResult<bool> {
        security::secure_storage_delete(key)
    }

    fn permission_query(&self, permission: OsPermission) -> OsCapabilityResult<PermissionStatus> {
        permissions::permission_query(permission)
    }

    fn permission_request(
        &self,
        request: &PermissionRequest,
    ) -> OsCapabilityResult<PermissionStatus> {
        permissions::permission_request(request)
    }

    fn biometrics_availability(&self) -> OsCapabilityResult<BiometricAvailability> {
        biometrics::biometrics_availability()
    }

    fn biometrics_authenticate(
        &self,
        request: &BiometricAuthRequest,
    ) -> OsCapabilityResult<BiometricAuthResult> {
        biometrics::biometrics_authenticate(request)
    }

    fn notification_send(
        &self,
        request: &OsNotificationRequest,
    ) -> OsCapabilityResult<OsNotificationReceipt> {
        notifications::notification_send(request)
    }

    fn notification_cancel(&self, id: &str) -> OsCapabilityResult<bool> {
        notifications::notification_cancel(id)
    }

    fn notification_request_push_token(&self) -> OsCapabilityResult<PushTokenResponse> {
        notifications::notification_request_push_token()
    }

    fn share(&self, request: &ShareRequest) -> OsCapabilityResult<ShareResult> {
        share_picker::share(request)
    }

    fn pick_files(&self, request: &FilePickerRequest) -> OsCapabilityResult<Vec<PickedItem>> {
        share_picker::pick_files(request)
    }

    fn pick_media(&self, request: &MediaPickerRequest) -> OsCapabilityResult<Vec<PickedItem>> {
        share_picker::pick_media(request)
    }

    fn save_file(&self, request: &SaveFileRequest) -> OsCapabilityResult<Option<PickedItem>> {
        share_picker::save_file(request)
    }

    fn deeplink_initial_links(&self) -> OsCapabilityResult<Vec<DeepLinkRecord>> {
        let refs: Vec<&str> = self
            .allowed_deep_link_schemes
            .iter()
            .map(String::as_str)
            .collect();
        let mut links = deeplink::deeplink_initial_links(&refs)?;
        links.extend(self.inbound_deep_links.drain());
        Ok(links)
    }

    fn deeplink_open_url(&self, url: &str) -> OsCapabilityResult<bool> {
        deeplink::deeplink_open_url(url)
    }

    fn deeplink_register_scheme(
        &self,
        request: &SchemeRegistrationRequest,
    ) -> OsCapabilityResult<()> {
        deeplink::deeplink_register_scheme(request)
    }

    fn clipboard_read(
        &self,
        format: ClipboardFormat,
    ) -> OsCapabilityResult<Option<ClipboardPayload>> {
        clipboard::clipboard_read(format)
    }

    fn clipboard_write(&self, payload: &ClipboardPayload) -> OsCapabilityResult<()> {
        clipboard::clipboard_write(payload)
    }

    fn device_state_snapshot(&self) -> OsCapabilityResult<DeviceStateSnapshot> {
        device_state::device_state_snapshot()
    }
}
