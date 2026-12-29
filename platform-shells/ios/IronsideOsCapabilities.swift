// IronsideOsCapabilities.swift
// Real 8-domain native iOS OS capabilities executor and governed bridge (ADR-0035).

#if canImport(UIKit)
import AVFoundation
import CoreGraphics
import Foundation
import LocalAuthentication
import Network
import Photos
import Security
import UIKit
import UniformTypeIdentifiers
import UserNotifications

public enum IronsideOsErrorCode: String, Codable, Error {
    case denied
    case restricted
    case permanentlyDenied = "permanently_denied"
    case cancelled
    case unavailable
    case unsupported
    case invalidInput = "invalid_input"
    case internalError = "internal"
}

public struct IronsideOsError: Error {
    public let code: IronsideOsErrorCode
    public let detail: String

    public init(_ code: IronsideOsErrorCode, _ detail: String) {
        self.code = code
        self.detail = detail
    }
}

public struct IronsideOsCapabilityResponse: Codable {
    public let ok: Bool
    public let status: String?
    public let code: String?
    public let error: String?
    public let approvalId: UInt64?

    enum CodingKeys: String, CodingKey {
        case ok, status, code, error
        case approvalId = "approval_id"
    }
}

private final class IronsideDocumentPickerDelegate: NSObject, UIDocumentPickerDelegate {
    private let onComplete: ([URL]?) -> Void
    private var finished = false

    init(onComplete: @escaping ([URL]?) -> Void) {
        self.onComplete = onComplete
        super.init()
    }

    func documentPicker(_ controller: UIDocumentPickerViewController, didPickDocumentsAt urls: [URL]) {
        guard !finished else { return }
        finished = true
        onComplete(urls)
    }

    func documentPickerWasCancelled(_ controller: UIDocumentPickerViewController) {
        guard !finished else { return }
        finished = true
        onComplete(nil)
    }
}

@objc(IronsideOsCapabilitiesBridge)
public final class IronsideOsCapabilitiesBridge: NSObject, IronsideOsCapabilitiesHost {
    private let decoder = JSONDecoder()
    private weak var viewController: UIViewController?
    private let stateLock = NSLock()
    private var pendingDeepLinks: [[String: Any]] = []
    private var apnsPushToken: String?
    private let pathMonitor = NWPathMonitor()
    private let pathQueue = DispatchQueue(label: "ai.yundu.ironside.os.netpath")
    private var currentNetwork: String = "unknown"
    private var currentNetworkMetered: Bool = false
    private var activePickerDelegate: IronsideDocumentPickerDelegate?

    @objc public override init() {
        super.init()
        startPathMonitor()
    }

    public convenience init(viewController: UIViewController?) {
        self.init()
        self.viewController = viewController
    }

    deinit {
        pathMonitor.cancel()
    }

    @objc public func attachViewController(_ viewController: UIViewController?) {
        self.viewController = viewController
    }

    /// Registers an APNs hex token received by `AppDelegate` for `request_push_token`.
    public func setApnsPushToken(_ token: String?) {
        stateLock.lock()
        apnsPushToken = token?.trimmingCharacters(in: .whitespacesAndNewlines)
        stateLock.unlock()
    }

    /// Enqueues an inbound URL from `UIApplicationDelegate` / `UISceneDelegate` for `consume_pending`.
    @objc public func handleIncomingUrl(_ url: URL) {
        let scheme = (url.scheme ?? "").lowercased()
        let record: [String: Any] = [
            "url": url.absoluteString,
            "scheme": scheme,
            "is_universal": scheme == "https" || scheme == "http",
        ]
        stateLock.lock()
        pendingDeepLinks.append(record)
        stateLock.unlock()
    }

    /// Dispatches any of the 8 unified `os.*` capability actions through Rust `AgentKernel`
    /// governance via generated `IronsideControlPlane` bindings.
    public func dispatchGovernedAction(
        handle: OpaquePointer,
        action: String,
        actor: String = "human",
        params: [String: Any]
    ) -> (rc: Int32, response: IronsideOsCapabilityResponse?) {
        let envelope: [String: Any] = [
            "action": action,
            "actor": actor,
            "params": params,
        ]
        guard JSONSerialization.isValidJSONObject(envelope),
              let data = try? JSONSerialization.data(withJSONObject: envelope),
              let jsonStr = String(data: data, encoding: .utf8)
        else {
            return (-1, IronsideOsCapabilityResponse(
                ok: false,
                status: nil,
                code: IronsideOsErrorCode.invalidInput.rawValue,
                error: "invalid JSON payload",
                approvalId: nil
            ))
        }
        let rc = IronsideControlPlane.dispatchOsCapabilityJson(handle, requestJson: jsonStr)
        guard let rawResult = IronsideControlPlane.takeOsCapabilityResultJson(handle),
              let resultData = rawResult.data(using: .utf8),
              let parsed = try? decoder.decode(IronsideOsCapabilityResponse.self, from: resultData)
        else {
            return (rc, nil)
        }
        return (rc, parsed)
    }

    /// Executes a canonical `CallbackOsCapabilityHost` JSON envelope
    /// `{"domain":"...","op":"...","params":{...}}` against real iOS frameworks.
    @objc public func executeNativeRequestJson(_ requestJson: String) -> String {
        guard let data = requestJson.data(using: .utf8),
              let root = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any],
              let domain = root["domain"] as? String,
              let op = root["op"] as? String
        else {
            return encodeError(.invalidInput, detail: "malformed capability JSON envelope")
        }
        let params = (root["params"] as? [String: Any]) ?? [:]
        switch domain {
        case "secure_storage":
            return handleSecureStorage(op: op, params: params)
        case "biometrics":
            return handleBiometrics(op: op, params: params)
        case "notifications":
            return handleNotifications(op: op, params: params)
        case "clipboard":
            return handleClipboard(op: op, params: params)
        case "share_picker":
            return handleSharePicker(op: op, params: params)
        case "deep_links":
            return handleDeepLinks(op: op, params: params)
        case "permissions":
            return handlePermissions(op: op, params: params)
        case "device_state":
            return handleDeviceState(op: op)
        default:
            return encodeError(.unsupported, detail: "unknown domain: \(domain)")
        }
    }

    // MARK: - 1. SecureStorage (Keychain)

    public func secureStorageGet(service: String, account: String) -> Result<Data?, IronsideOsErrorCode> {
        guard isValidIdentifier(service), isValidIdentifier(account) else { return .failure(.invalidInput) }
        let query: [CFString: Any] = [
            kSecClass: kSecClassGenericPassword,
            kSecAttrService: service,
            kSecAttrAccount: account,
            kSecReturnData: true,
            kSecMatchLimit: kSecMatchLimitOne,
        ]
        var item: CFTypeRef?
        let status = SecItemCopyMatching(query as CFDictionary, &item)
        if status == errSecItemNotFound {
            return .success(nil)
        }
        guard status == errSecSuccess else {
            return .failure(Self.normalizeSecStatus(status))
        }
        return .success(item as? Data)
    }

    public func secureStorageSet(service: String, account: String, secret: Data) -> Result<Void, IronsideOsErrorCode> {
        guard isValidIdentifier(service), isValidIdentifier(account) else { return .failure(.invalidInput) }
        let addQuery: [CFString: Any] = [
            kSecClass: kSecClassGenericPassword,
            kSecAttrService: service,
            kSecAttrAccount: account,
            kSecAttrAccessible: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
            kSecValueData: secret,
        ]
        var status = SecItemAdd(addQuery as CFDictionary, nil)
        if status == errSecDuplicateItem {
            let matchQuery: [CFString: Any] = [
                kSecClass: kSecClassGenericPassword,
                kSecAttrService: service,
                kSecAttrAccount: account,
            ]
            let updateAttrs: [CFString: Any] = [
                kSecAttrAccessible: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
                kSecValueData: secret,
            ]
            status = SecItemUpdate(matchQuery as CFDictionary, updateAttrs as CFDictionary)
        }
        guard status == errSecSuccess else {
            return .failure(Self.normalizeSecStatus(status))
        }
        return .success(())
    }

    public func secureStorageDelete(service: String, account: String) -> Result<Bool, IronsideOsErrorCode> {
        guard isValidIdentifier(service), isValidIdentifier(account) else { return .failure(.invalidInput) }
        let query: [CFString: Any] = [
            kSecClass: kSecClassGenericPassword,
            kSecAttrService: service,
            kSecAttrAccount: account,
        ]
        let status = SecItemDelete(query as CFDictionary)
        if status == errSecItemNotFound {
            return .success(false)
        }
        guard status == errSecSuccess else {
            return .failure(Self.normalizeSecStatus(status))
        }
        return .success(true)
    }

    private func handleSecureStorage(op: String, params: [String: Any]) -> String {
        let service = params["service"] as? String ?? ""
        let account = params["account"] as? String ?? ""
        switch op {
        case "get":
            switch secureStorageGet(service: service, account: account) {
            case let .success(data?):
                return encodeOk(["found": true, "secret_base64": data.base64EncodedString()])
            case .success(nil):
                return encodeOk(["found": false])
            case let .failure(code):
                return encodeError(code, detail: "keychain get failed")
            }
        case "set":
            let secretData: Data
            if let b64 = params["secret_base64"] as? String, let decoded = Data(base64Encoded: b64) {
                secretData = decoded
            } else if let plain = params["secret"] as? String, let utf8 = plain.data(using: .utf8) {
                secretData = utf8
            } else {
                return encodeError(.invalidInput, detail: "missing or invalid secret_base64")
            }
            switch secureStorageSet(service: service, account: account, secret: secretData) {
            case .success:
                return encodeOk([:])
            case let .failure(code):
                return encodeError(code, detail: "keychain set failed")
            }
        case "delete":
            switch secureStorageDelete(service: service, account: account) {
            case let .success(deleted):
                return encodeOk(["deleted": deleted])
            case let .failure(code):
                return encodeError(code, detail: "keychain delete failed")
            }
        default:
            return encodeError(.unsupported, detail: "unknown secure_storage op: \(op)")
        }
    }

    // MARK: - 2. Biometrics (LocalAuthentication)

    public func biometricsAvailability() -> [String: Any] {
        let bioCtx = LAContext()
        var bioErr: NSError?
        let bioAvailable = bioCtx.canEvaluatePolicy(.deviceOwnerAuthenticationWithBiometrics, error: &bioErr)

        let fallbackCtx = LAContext()
        var fallbackErr: NSError?
        let fallbackAvailable = fallbackCtx.canEvaluatePolicy(.deviceOwnerAuthentication, error: &fallbackErr)

        let kind = Self.biometryKindString(bioCtx.biometryType)
        let enrolled: Bool
        if bioAvailable {
            enrolled = true
        } else if let err = bioErr, LAError.Code(rawValue: err.code) == .biometryNotEnrolled {
            enrolled = false
        } else {
            enrolled = false
        }
        var out: [String: Any] = [
            "available": bioAvailable,
            "enrolled": enrolled,
            "kind": kind,
            "fallback_available": fallbackAvailable,
        ]
        if let desc = bioErr?.localizedDescription {
            out["reason"] = desc
        }
        return out
    }

    public func biometricsAuthenticate(
        reason: String,
        allowDeviceCredentialFallback: Bool,
        cancelLabel: String?
    ) -> Result<[String: Any], IronsideOsError> {
        let trimmed = reason.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            return .failure(IronsideOsError(.invalidInput, "biometric reason must not be empty"))
        }
        let context = LAContext()
        if let cancelLabel, !cancelLabel.isEmpty {
            context.localizedCancelTitle = cancelLabel
        }
        let policy: LAPolicy = allowDeviceCredentialFallback
            ? .deviceOwnerAuthentication
            : .deviceOwnerAuthenticationWithBiometrics
        var checkErr: NSError?
        guard context.canEvaluatePolicy(policy, error: &checkErr) else {
            let code = checkErr.map(Self.normalizeBiometricError) ?? .unavailable
            return .failure(IronsideOsError(code, checkErr?.localizedDescription ?? "biometrics unavailable"))
        }
        let usedKind = Self.biometryKindString(context.biometryType)
        let outcome: (Bool, NSError?)? = awaitAsync(timeoutSeconds: 60.0) { finish in
            context.evaluatePolicy(policy, localizedReason: trimmed) { success, err in
                finish((success, err as NSError?))
            }
        }
        guard let (success, evalErr) = outcome else {
            return .failure(IronsideOsError(.cancelled, "biometric evaluation timed out"))
        }
        if success {
            let resolvedKind = (usedKind == "none" && allowDeviceCredentialFallback)
                ? "device_credential"
                : usedKind
            return .success(["authenticated": true, "used_kind": resolvedKind])
        }
        let code = evalErr.map(Self.normalizeBiometricError) ?? .denied
        return .failure(IronsideOsError(code, evalErr?.localizedDescription ?? "authentication failed"))
    }

    private func handleBiometrics(op: String, params: [String: Any]) -> String {
        switch op {
        case "availability":
            return encodeOk(biometricsAvailability())
        case "authenticate":
            let reason = params["reason"] as? String ?? ""
            let fallback = params["allow_device_credential_fallback"] as? Bool ?? false
            let cancelLabel = params["cancel_label"] as? String
            switch biometricsAuthenticate(
                reason: reason,
                allowDeviceCredentialFallback: fallback,
                cancelLabel: cancelLabel
            ) {
            case let .success(data):
                return encodeOk(data)
            case let .failure(err):
                return encodeError(err.code, detail: err.detail)
            }
        default:
            return encodeError(.unsupported, detail: "unknown biometrics op: \(op)")
        }
    }

    // MARK: - 3. Notifications (UserNotifications)

    public func authorizeNotifications() -> Result<Bool, IronsideOsError> {
        let center = UNUserNotificationCenter.current()
        let outcome: (Bool, Error?)? = awaitAsync(timeoutSeconds: 30.0) { finish in
            center.requestAuthorization(options: [.alert, .badge, .sound]) { granted, err in
                finish((granted, err))
            }
        }
        guard let (granted, err) = outcome else {
            return .failure(IronsideOsError(.cancelled, "notification authorization timed out"))
        }
        if let err {
            return .failure(IronsideOsError(.internalError, err.localizedDescription))
        }
        return .success(granted)
    }

    public func postNotification(
        id: String?,
        title: String,
        subtitle: String?,
        body: String,
        badge: NSNumber?,
        sound: Bool
    ) -> Result<[String: Any], IronsideOsError> {
        guard !title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            || !body.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        else {
            return .failure(IronsideOsError(.invalidInput, "notification title and body cannot both be empty"))
        }
        let identifier = (id?.isEmpty == false) ? id! : "ironside-\(UUID().uuidString)"
        let content = UNMutableNotificationContent()
        content.title = title
        if let subtitle, !subtitle.isEmpty {
            content.subtitle = subtitle
        }
        content.body = body
        if let badge {
            content.badge = badge
        }
        if sound {
            content.sound = .default
        }
        let request = UNNotificationRequest(identifier: identifier, content: content, trigger: nil)
        let center = UNUserNotificationCenter.current()
        let addErr: Error?? = awaitAsync(timeoutSeconds: 10.0) { finish in
            center.add(request) { err in
                finish(err)
            }
        }
        guard let unwrapped = addErr else {
            return .failure(IronsideOsError(.internalError, "notification scheduling timed out"))
        }
        if let err = unwrapped {
            return .failure(IronsideOsError(.internalError, err.localizedDescription))
        }
        return .success(["id": identifier, "delivered": true])
    }

    private func handleNotifications(op: String, params: [String: Any]) -> String {
        switch op {
        case "authorize":
            switch authorizeNotifications() {
            case let .success(granted):
                return encodeOk(["granted": granted, "status": granted ? "granted" : "denied"])
            case let .failure(err):
                return encodeError(err.code, detail: err.detail)
            }
        case "post":
            let id = params["id"] as? String
            let title = params["title"] as? String ?? ""
            let subtitle = params["subtitle"] as? String
            let body = params["body"] as? String ?? ""
            let badge = params["badge"] as? NSNumber
            let sound = params["sound"] as? Bool ?? true
            switch postNotification(id: id, title: title, subtitle: subtitle, body: body, badge: badge, sound: sound) {
            case let .success(data):
                return encodeOk(data)
            case let .failure(err):
                return encodeError(err.code, detail: err.detail)
            }
        case "cancel":
            guard let id = params["id"] as? String, !id.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
                return encodeError(.invalidInput, detail: "missing notification id")
            }
            let center = UNUserNotificationCenter.current()
            center.removePendingNotificationRequests(withIdentifiers: [id])
            center.removeDeliveredNotifications(withIdentifiers: [id])
            return encodeOk(["cancelled": true])
        case "request_push_token":
            stateLock.lock()
            let tok = apnsPushToken
            stateLock.unlock()
            if let tok, !tok.isEmpty {
                return encodeOk(["token": tok, "provider": "apns"])
            }
            return encodeError(.unavailable, detail: "APNs push token not yet registered by AppDelegate")
        default:
            return encodeError(.unsupported, detail: "unknown notifications op: \(op)")
        }
    }

    // MARK: - 4. Clipboard (UIPasteboard.general)

    private func handleClipboard(op: String, params: [String: Any]) -> String {
        switch op {
        case "read_text":
            let text: String? = runOnMainSync { UIPasteboard.general.string }
            if let text {
                return encodeOk(["found": true, "text": text])
            }
            return encodeOk(["found": false])
        case "write_text":
            guard let text = params["text"] as? String else {
                return encodeError(.invalidInput, detail: "missing clipboard text")
            }
            runOnMainSync { UIPasteboard.general.string = text }
            return encodeOk([:])
        case "clear":
            runOnMainSync { UIPasteboard.general.items = [] }
            return encodeOk(["cleared": true])
        case "has_image":
            let hasImage: Bool = runOnMainSync { UIPasteboard.general.hasImages }
            return encodeOk(["has_image": hasImage])
        case "read":
            let fmt = params["format"] as? String ?? "text"
            return handleClipboardRead(format: fmt)
        case "write":
            let fmt = params["format"] as? String ?? "text"
            return handleClipboardWrite(format: fmt, params: params)
        default:
            return encodeError(.unsupported, detail: "unknown clipboard op: \(op)")
        }
    }

    private func handleClipboardRead(format: String) -> String {
        switch format {
        case "text":
            let text: String? = runOnMainSync { UIPasteboard.general.string }
            return text.map { encodeOk(["found": true, "text": $0]) } ?? encodeOk(["found": false])
        case "html":
            let html: String? = runOnMainSync {
                if let data = UIPasteboard.general.data(forPasteboardType: UTType.html.identifier) {
                    return String(data: data, encoding: .utf8)
                }
                return UIPasteboard.general.value(forPasteboardType: UTType.html.identifier) as? String
            }
            let alt: String? = runOnMainSync { UIPasteboard.general.string }
            guard let html else { return encodeOk(["found": false]) }
            var out: [String: Any] = ["found": true, "html": html]
            if let alt { out["alt_text"] = alt }
            return encodeOk(out)
        case "image_rgba":
            let encoded: [String: Any]? = runOnMainSync {
                guard let image = UIPasteboard.general.image, let cgImage = image.cgImage else { return nil }
                let width = cgImage.width
                let height = cgImage.height
                guard width > 0, height > 0 else { return nil }
                var rgba = Data(count: width * height * 4)
                let ok: Bool = rgba.withUnsafeMutableBytes { raw in
                    guard let base = raw.baseAddress,
                          let ctx = CGContext(
                              data: base,
                              width: width,
                              height: height,
                              bitsPerComponent: 8,
                              bytesPerRow: width * 4,
                              space: CGColorSpaceCreateDeviceRGB(),
                              bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
                          )
                    else { return false }
                    ctx.draw(cgImage, in: CGRect(x: 0, y: 0, width: width, height: height))
                    return true
                }
                guard ok else { return nil }
                return ["found": true, "width": width, "height": height, "rgba_base64": rgba.base64EncodedString()]
            }
            return encoded.map { encodeOk($0) } ?? encodeOk(["found": false])
        case "files":
            let paths: [String] = runOnMainSync {
                (UIPasteboard.general.urls ?? []).map { $0.isFileURL ? $0.path : $0.absoluteString }
            }
            if paths.isEmpty { return encodeOk(["found": false]) }
            return encodeOk(["found": true, "paths": paths])
        default:
            return encodeError(.unsupported, detail: "unsupported clipboard format: \(format)")
        }
    }

    private func handleClipboardWrite(format: String, params: [String: Any]) -> String {
        switch format {
        case "text":
            guard let text = params["text"] as? String else {
                return encodeError(.invalidInput, detail: "missing text")
            }
            runOnMainSync { UIPasteboard.general.string = text }
            return encodeOk([:])
        case "html":
            guard let html = params["html"] as? String else {
                return encodeError(.invalidInput, detail: "missing html")
            }
            let alt = params["alt_text"] as? String
            runOnMainSync {
                var item: [String: Any] = [UTType.html.identifier: Data(html.utf8)]
                if let alt { item[UTType.utf8PlainText.identifier] = alt }
                UIPasteboard.general.setItems([item], options: [:])
            }
            return encodeOk([:])
        case "image_rgba":
            guard let width = (params["width"] as? NSNumber)?.intValue,
                  let height = (params["height"] as? NSNumber)?.intValue,
                  width > 0, height > 0,
                  let b64 = params["rgba_base64"] as? String,
                  let rgba = Data(base64Encoded: b64),
                  rgba.count == width * height * 4
            else {
                return encodeError(.invalidInput, detail: "invalid image_rgba payload")
            }
            let wrote: Bool = runOnMainSync {
                guard let provider = CGDataProvider(data: rgba as CFData),
                      let cgImage = CGImage(
                          width: width,
                          height: height,
                          bitsPerComponent: 8,
                          bitsPerPixel: 32,
                          bytesPerRow: width * 4,
                          space: CGColorSpaceCreateDeviceRGB(),
                          bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.last.rawValue),
                          provider: provider,
                          decode: nil,
                          shouldInterpolate: false,
                          intent: .defaultIntent
                      )
                else { return false }
                UIPasteboard.general.image = UIImage(cgImage: cgImage)
                return true
            }
            return wrote ? encodeOk([:]) : encodeError(.internalError, detail: "failed to construct UIImage")
        case "files":
            guard let paths = params["paths"] as? [String], !paths.isEmpty else {
                return encodeError(.invalidInput, detail: "missing file paths")
            }
            let urls = paths.compactMap { p -> URL? in
                p.contains("://") ? URL(string: p) : URL(fileURLWithPath: p)
            }
            runOnMainSync { UIPasteboard.general.urls = urls }
            return encodeOk([:])
        default:
            return encodeError(.unsupported, detail: "unsupported clipboard write format: \(format)")
        }
    }

    // MARK: - 5. ShareAndPicker (UIActivityViewController / UIDocumentPickerViewController)

    private func handleSharePicker(op: String, params: [String: Any]) -> String {
        switch op {
        case "share", "share_text", "share_url":
            var items: [Any] = []
            if let text = params["text"] as? String, !text.isEmpty {
                items.append(text)
            }
            if let urlStr = params["url"] as? String, !urlStr.isEmpty, let url = URL(string: urlStr) {
                items.append(url)
            }
            if let paths = params["file_paths"] as? [String] {
                for p in paths where !p.isEmpty {
                    items.append(p.contains("://") ? (URL(string: p) ?? URL(fileURLWithPath: p)) : URL(fileURLWithPath: p))
                }
            }
            guard !items.isEmpty else {
                return encodeError(.invalidInput, detail: "share payload is empty")
            }
            guard let presenter = currentPresenter() else {
                return encodeError(.unavailable, detail: "no active UIViewController to present share sheet")
            }
            let outcome: (Bool, String?, Error?)? = awaitAsync(timeoutSeconds: 120.0) { finish in
                DispatchQueue.main.async {
                    let vc = UIActivityViewController(activityItems: items, applicationActivities: nil)
                    if let pop = vc.popoverPresentationController {
                        pop.sourceView = presenter.view
                        pop.sourceRect = CGRect(
                            x: presenter.view.bounds.midX,
                            y: presenter.view.bounds.midY,
                            width: 1,
                            height: 1
                        )
                    }
                    vc.completionWithItemsHandler = { activityType, completed, _, error in
                        finish((completed, activityType?.rawValue, error))
                    }
                    presenter.present(vc, animated: true)
                }
            }
            guard let (completed, activity, err) = outcome else {
                return encodeError(.cancelled, detail: "share sheet timed out")
            }
            if let err {
                return encodeError(.internalError, detail: err.localizedDescription)
            }
            if !completed {
                return encodeError(.cancelled, detail: "user dismissed share sheet")
            }
            var data: [String: Any] = ["completed": true]
            if let activity { data["target_activity"] = activity }
            return encodeOk(data)

        case "pick_files":
            guard let presenter = currentPresenter() else {
                return encodeError(.unavailable, detail: "no active UIViewController to present document picker")
            }
            let multiple = params["multiple"] as? Bool ?? false
            let directory = params["directory"] as? Bool ?? false
            let contentTypes = Self.resolveContentTypes(directory: directory, rawFilters: params["filters"] as? [[String: Any]])
            let picked: [URL]?? = awaitAsync(timeoutSeconds: 180.0) { [weak self] finish in
                DispatchQueue.main.async {
                    guard let self else { finish(nil); return }
                    let picker = UIDocumentPickerViewController(forOpeningContentTypes: contentTypes, asCopy: false)
                    picker.allowsMultipleSelection = multiple
                    let delegate = IronsideDocumentPickerDelegate { [weak self] urls in
                        self?.activePickerDelegate = nil
                        finish(urls)
                    }
                    self.activePickerDelegate = delegate
                    picker.delegate = delegate
                    presenter.present(picker, animated: true)
                }
            }
            guard let urlsOpt = picked else {
                return encodeError(.cancelled, detail: "document picker timed out")
            }
            guard let urls = urlsOpt else {
                return encodeError(.cancelled, detail: "user cancelled document picker")
            }
            return encodeOk(["items": urls.map(Self.pickedItemDictionary(for:))])

        case "pick_media", "save_file":
            return encodeError(.unsupported, detail: "\(op) requires host PHPicker/export delegate wiring")
        default:
            return encodeError(.unsupported, detail: "unknown share_picker op: \(op)")
        }
    }

    // MARK: - 6. DeepLink

    private func handleDeepLinks(op: String, params: [String: Any]) -> String {
        switch op {
        case "consume_pending":
            stateLock.lock()
            let drained = pendingDeepLinks
            pendingDeepLinks.removeAll(keepingCapacity: true)
            stateLock.unlock()
            return encodeOk(["links": drained])
        case "open_url":
            guard let raw = params["url"] as? String,
                  !raw.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
                  let url = URL(string: raw),
                  let scheme = url.scheme?.lowercased()
            else {
                return encodeError(.invalidInput, detail: "invalid URL")
            }
            if ["javascript", "file", "data", "vbscript"].contains(scheme) {
                return encodeError(.denied, detail: "blocked unsafe URL scheme: \(scheme)")
            }
            let opened: Bool? = awaitAsync(timeoutSeconds: 10.0) { finish in
                DispatchQueue.main.async {
                    UIApplication.shared.open(url, options: [:]) { success in
                        finish(success)
                    }
                }
            }
            return encodeOk(["opened": opened ?? false])
        case "register_scheme":
            guard let scheme = params["scheme"] as? String, !scheme.isEmpty else {
                return encodeError(.invalidInput, detail: "missing scheme")
            }
            let target = scheme.lowercased()
            let urlTypes = Bundle.main.object(forInfoDictionaryKey: "CFBundleURLTypes") as? [[String: Any]] ?? []
            let declared = urlTypes.contains { entry in
                let schemes = entry["CFBundleURLSchemes"] as? [String] ?? []
                return schemes.contains { $0.lowercased() == target }
            }
            return declared
                ? encodeOk(["registered": true])
                : encodeError(.unsupported, detail: "URL scheme '\(scheme)' must be declared in Info.plist CFBundleURLTypes")
        default:
            return encodeError(.unsupported, detail: "unknown deep_links op: \(op)")
        }
    }

    // MARK: - 7. Permissions

    private func handlePermissions(op: String, params: [String: Any]) -> String {
        guard let perm = params["permission"] as? String, !perm.isEmpty else {
            return encodeError(.invalidInput, detail: "missing permission name")
        }
        switch op {
        case "check":
            return encodeOk(["status": checkPermissionStatus(perm)])
        case "request":
            return encodeOk(["status": requestPermissionStatus(perm)])
        default:
            return encodeError(.unsupported, detail: "unknown permissions op: \(op)")
        }
    }

    private func checkPermissionStatus(_ permission: String) -> String {
        switch permission {
        case "notifications":
            let settings: UNNotificationSettings? = awaitAsync(timeoutSeconds: 5.0) { finish in
                UNUserNotificationCenter.current().getNotificationSettings { finish($0) }
            }
            guard let settings else { return "not_determined" }
            switch settings.authorizationStatus {
            case .authorized, .ephemeral: return "granted"
            case .provisional: return "limited"
            case .denied: return "denied"
            case .notDetermined: return "not_determined"
            @unknown default: return "not_determined"
            }
        case "camera":
            return Self.mapAvStatus(AVCaptureDevice.authorizationStatus(for: .video))
        case "microphone":
            return Self.mapAvStatus(AVCaptureDevice.authorizationStatus(for: .audio))
        case "photos":
            return Self.mapPhotoStatus(PHPhotoLibrary.authorizationStatus(for: .readWrite))
        case "biometrics":
            var err: NSError?
            let ok = LAContext().canEvaluatePolicy(.deviceOwnerAuthenticationWithBiometrics, error: &err)
            if ok { return "granted" }
            if let err, LAError.Code(rawValue: err.code) == .biometryLockout { return "restricted" }
            return "denied"
        case "files":
            return "granted"
        case "location_when_in_use", "location_always", "contacts", "bluetooth":
            return "not_determined"
        default:
            return "unsupported"
        }
    }

    private func requestPermissionStatus(_ permission: String) -> String {
        switch permission {
        case "notifications":
            switch authorizeNotifications() {
            case let .success(granted): return granted ? "granted" : "denied"
            case .failure: return "denied"
            }
        case "camera":
            let granted: Bool? = awaitAsync(timeoutSeconds: 30.0) { finish in
                AVCaptureDevice.requestAccess(for: .video) { finish($0) }
            }
            return (granted == true) ? "granted" : "denied"
        case "microphone":
            let granted: Bool? = awaitAsync(timeoutSeconds: 30.0) { finish in
                AVCaptureDevice.requestAccess(for: .audio) { finish($0) }
            }
            return (granted == true) ? "granted" : "denied"
        case "photos":
            let status: PHAuthorizationStatus? = awaitAsync(timeoutSeconds: 30.0) { finish in
                PHPhotoLibrary.requestAuthorization(for: .readWrite) { finish($0) }
            }
            return status.map(Self.mapPhotoStatus) ?? "denied"
        case "biometrics", "files":
            return checkPermissionStatus(permission)
        default:
            return "unsupported"
        }
    }

    // MARK: - 8. DeviceState

    private func handleDeviceState(op: String) -> String {
        guard op == "sample" else {
            return encodeError(.unsupported, detail: "unknown device_state op: \(op)")
        }
        return encodeOk(sampleRichDeviceState())
    }

    public func sampleRichDeviceState() -> [String: Any] {
        let (level, state, osVersion): (Float, UIDevice.BatteryState, String) = runOnMainSync {
            let device = UIDevice.current
            device.isBatteryMonitoringEnabled = true
            return (device.batteryLevel, device.batteryState, device.systemVersion)
        }
        let charging = (state == .charging || state == .full)
        let powerSource: String
        switch state {
        case .charging, .full: powerSource = "ac"
        case .unplugged: powerSource = "battery"
        case .unknown: powerSource = "unknown"
        @unknown default: powerSource = "unknown"
        }
        let thermal: String
        switch ProcessInfo.processInfo.thermalState {
        case .nominal: thermal = "nominal"
        case .fair: thermal = "fair"
        case .serious: thermal = "serious"
        case .critical: thermal = "critical"
        @unknown default: thermal = "nominal"
        }
        stateLock.lock()
        let net = currentNetwork
        let metered = currentNetworkMetered
        stateLock.unlock()

        var out: [String: Any] = [
            "network": net,
            "network_metered": metered,
            "charging": charging,
            "power_source": powerSource,
            "low_power_mode": ProcessInfo.processInfo.isLowPowerModeEnabled,
            "thermal_state": thermal,
            "os_version": osVersion,
            "battery_level": level >= 0 ? level : -1.0,
        ]
        if level >= 0 {
            out["battery_level_percent"] = Int((Double(level) * 100.0).rounded().clamped(to: 0.0...100.0))
        }
        return out
    }

    /// Samples current iOS device power & thermal state without spawning subprocesses.
    public static func sampleDeviceState() -> [String: Any] {
        let device = UIDevice.current
        device.isBatteryMonitoringEnabled = true
        let thermal: String = switch ProcessInfo.processInfo.thermalState {
        case .nominal: "nominal"
        case .fair: "fair"
        case .serious: "serious"
        case .critical: "critical"
        @unknown default: "nominal"
        }
        var out: [String: Any] = [
            "battery_level": device.batteryLevel >= 0 ? device.batteryLevel : -1.0,
            "low_power_mode": ProcessInfo.processInfo.isLowPowerModeEnabled,
            "thermal_state": thermal,
            "os_version": device.systemVersion,
        ]
        if device.batteryLevel >= 0 {
            out["battery_level_percent"] = Int((Double(device.batteryLevel) * 100.0).rounded())
        }
        return out
    }

    /// Normalizes iOS Keychain `OSStatus` and `LAError` codes into canonical cross-platform error codes.
    public static func normalizeSecStatus(_ status: OSStatus) -> IronsideOsErrorCode {
        switch status {
        case errSecAuthFailed, errSecInteractionNotAllowed:
            return .denied
        case errSecUserCanceled:
            return .cancelled
        case errSecUnimplemented:
            return .unsupported
        case errSecParam:
            return .invalidInput
        default:
            return .internalError
        }
    }

    public static func normalizeBiometricError(_ error: NSError) -> IronsideOsErrorCode {
        switch LAError.Code(rawValue: error.code) {
        case .userCancel, .appCancel, .systemCancel:
            return .cancelled
        case .authenticationFailed:
            return .denied
        case .biometryLockout:
            return .restricted
        case .biometryNotAvailable, .biometryNotEnrolled, .passcodeNotSet:
            return .unavailable
        default:
            return .internalError
        }
    }

    // MARK: - Internal Helpers

    private func startPathMonitor() {
        pathMonitor.pathUpdateHandler = { [weak self] path in
            guard let self else { return }
            let kind: String
            if path.status != .satisfied {
                kind = "offline"
            } else if path.usesInterfaceType(.wifi) {
                kind = "wifi"
            } else if path.usesInterfaceType(.cellular) {
                kind = "cellular"
            } else if path.usesInterfaceType(.wiredEthernet) {
                kind = "ethernet"
            } else {
                kind = "unknown"
            }
            self.stateLock.lock()
            self.currentNetwork = kind
            self.currentNetworkMetered = path.isExpensive
            self.stateLock.unlock()
        }
        pathMonitor.start(queue: pathQueue)
    }

    private func currentPresenter() -> UIViewController? {
        runOnMainSync {
            guard let root = self.viewController else { return nil }
            var top = root
            while let presented = top.presentedViewController {
                top = presented
            }
            return top
        }
    }

    private func runOnMainSync<T>(_ work: () -> T) -> T {
        if Thread.isMainThread {
            return work()
        }
        return DispatchQueue.main.sync(execute: work)
    }

    /// Bridges an async iOS system API synchronously without deadlocking the main thread:
    /// pumps `RunLoop.current` if invoked on the main thread, or waits on `DispatchSemaphore` off-main.
    private func awaitAsync<T>(
        timeoutSeconds: TimeInterval,
        _ start: (@escaping (T) -> Void) -> Void
    ) -> T? {
        let lock = NSLock()
        var result: T?
        var completed = false
        let sem = DispatchSemaphore(value: 0)
        start { value in
            lock.lock()
            if !completed {
                result = value
                completed = true
                lock.unlock()
                sem.signal()
            } else {
                lock.unlock()
            }
        }
        let deadline = Date(timeIntervalSinceNow: timeoutSeconds)
        if Thread.isMainThread {
            while Date() < deadline {
                lock.lock()
                let done = completed
                let val = result
                lock.unlock()
                if done { return val }
                RunLoop.current.run(mode: .default, before: Date(timeIntervalSinceNow: 0.015))
            }
            lock.lock()
            let val = completed ? result : nil
            lock.unlock()
            return val
        }
        _ = sem.wait(timeout: .now() + timeoutSeconds)
        lock.lock()
        let val = completed ? result : nil
        lock.unlock()
        return val
    }

    private func isValidIdentifier(_ value: String) -> Bool {
        !value.isEmpty && !value.unicodeScalars.contains { CharacterSet.controlCharacters.contains($0) }
    }

    private static func biometryKindString(_ biometryType: LABiometryType) -> String {
        switch biometryType {
        case .touchID:
            return "fingerprint"
        case .faceID:
            return "face"
        case .none:
            return "none"
        default:
            if #available(iOS 17.0, *), biometryType == .opticID {
                return "iris"
            }
            return "none"
        }
    }

    private static func mapAvStatus(_ status: AVAuthorizationStatus) -> String {
        switch status {
        case .authorized: return "granted"
        case .denied: return "denied"
        case .restricted: return "restricted"
        case .notDetermined: return "not_determined"
        @unknown default: return "not_determined"
        }
    }

    private static func mapPhotoStatus(_ status: PHAuthorizationStatus) -> String {
        switch status {
        case .authorized: return "granted"
        case .limited: return "limited"
        case .denied: return "denied"
        case .restricted: return "restricted"
        case .notDetermined: return "not_determined"
        @unknown default: return "not_determined"
        }
    }

    private static func resolveContentTypes(
        directory: Bool,
        rawFilters: [[String: Any]]?
    ) -> [UTType] {
        if directory { return [.folder] }
        var types: [UTType] = []
        for filter in rawFilters ?? [] {
            for ext in (filter["extensions"] as? [String]) ?? [] {
                let cleaned = ext.trimmingCharacters(in: CharacterSet(charactersIn: ". "))
                if let ut = UTType(filenameExtension: cleaned) {
                    types.append(ut)
                }
            }
        }
        return types.isEmpty ? [.item] : types
    }

    private static func pickedItemDictionary(for url: URL) -> [String: Any] {
        let accessed = url.startAccessingSecurityScopedResource()
        defer { if accessed { url.stopAccessingSecurityScopedResource() } }
        var item: [String: Any] = [
            "path_or_uri": url.isFileURL ? url.path : url.absoluteString,
            "display_name": url.lastPathComponent,
        ]
        if let ut = UTType(filenameExtension: url.pathExtension), let mime = ut.preferredMIMEType {
            item["mime_type"] = mime
        }
        if let values = try? url.resourceValues(forKeys: [.fileSizeKey]), let size = values.fileSize {
            item["size_bytes"] = size
        }
        return item
    }

    private func encodeOk(_ data: [String: Any]) -> String {
        encodeJson(["ok": true, "data": data])
    }

    private func encodeError(_ code: IronsideOsErrorCode, detail: String) -> String {
        encodeJson(["ok": false, "code": code.rawValue, "error": detail])
    }

    private func encodeJson(_ object: [String: Any]) -> String {
        guard JSONSerialization.isValidJSONObject(object),
              let data = try? JSONSerialization.data(withJSONObject: object),
              let str = String(data: data, encoding: .utf8)
        else {
            return "{\"ok\":false,\"code\":\"internal\",\"error\":\"json encoding failed\"}"
        }
        return str
    }
}

private extension Double {
    func clamped(to range: ClosedRange<Double>) -> Double {
        min(max(self, range.lowerBound), range.upperBound)
    }
}
#endif
