import QuartzCore
import UIKit
#if canImport(CIronsideBridge)
import CIronsideBridge
#endif

/// Thin iOS Platform Embedder lifecycle coordinator (ADR-0041, < 180 lines).
///
/// Composes the 6 dedicated embedder modules: `IronsideMetalView`, `IronsideKeyboardInsetAnimator`,
/// `IronsidePlatformViewHost`, `IronsideTextInputBridge`, `IronsideAccessibilityBridge`, and
/// `IronsideSystemCapabilities`.
public final class IronsideViewController: UIViewController {
    private let registeredAppName: String?
    private var appHandle: OpaquePointer?
    private let clockStart = CACurrentMediaTime()

    private lazy var metalView = IronsideMetalView(frame: .zero)
    private lazy var textInputBridge = IronsideTextInputBridge(frame: .zero)
    private var keyboardAnimator: IronsideKeyboardInsetAnimator?
    private var platformViewHost: IronsidePlatformViewHost?
    private var accessibilityBridge: IronsideAccessibilityBridge?
    private var systemCapabilities: IronsideSystemCapabilities?
    private var glassTabBar: IronsideGlassTabBar?
    private var tabBarRevision: UInt64 = 0
    #if DEBUG
    private var previewHost: IronsidePreviewHost?
    #endif

    public init(registeredAppName: String? = nil) { self.registeredAppName = registeredAppName; super.init(nibName: nil, bundle: nil) }
    @available(*, unavailable) public required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }
    public override var preferredStatusBarStyle: UIStatusBarStyle { systemCapabilities?.preferredStatusBarStyle() ?? .default }
    public override func loadView() { view = metalView }

    public override func viewDidLoad() {
        super.viewDidLoad()

        textInputBridge.frame = view.bounds
        textInputBridge.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        textInputBridge.onDidMutate = { [weak self] in self?.renderFrameAndSync() }
        view.addSubview(textInputBridge)
        textInputBridge.installEditMenu(on: view)

        let a11y = IronsideAccessibilityBridge(hostView: view)
        a11y.onDidDispatchAction = { [weak self] in self?.renderFrameAndSync() }
        accessibilityBridge = a11y
        let caps = IronsideSystemCapabilities(
            onNeedsRedraw: { [weak self] in self?.renderFrameAndSync() },
            onStatusBarStyleChanged: { [weak self] in self?.setNeedsStatusBarAppearanceUpdate() }
        )
        systemCapabilities = caps
        let pvHost = IronsidePlatformViewHost(
            hostView: view,
            onDidDispatchEvent: { [weak self] in self?.renderFrameAndSync() },
            onNativeFocusChanged: { [weak self] focused in if focused { self?.textInputBridge.syncFirstResponder(nativeControlFocused: true) } }
        )
        platformViewHost = pvHost
        keyboardAnimator = IronsideKeyboardInsetAnimator(hostView: view) { [weak self] height in
            guard let self, let handle = self.appHandle else { return }
            _ = ironside_app_set_soft_keyboard_height(handle, Float(height))
            self.renderFrameAndSync()
        }
        appHandle = createAppHandle()
        textInputBridge.appHandle = appHandle; a11y.attach(handle: appHandle); pvHost.attach(handle: appHandle)
        caps.attach(handle: appHandle, traitCollection: traitCollection)
        if let handle = appHandle {
            caps.installEngineCallbacks(handle: handle) { [weak self] in
                guard let self, let h = self.appHandle, ironside_app_state(h) == 2 else { return }
                if ironside_app_sync_kernel(h) == 1 { self.renderFrameAndSync() }
            }
        }

        metalView.onDisplayLinkTick = { [weak self] in self?.handleDisplayLinkTick() }
        if registeredAppName == nil || registeredAppName == "daypulse" {
            glassTabBar = IronsideGlassTabBar.install(in: view) { [weak self] tabValue in
                guard let self, let handle = self.appHandle else { return }
                self.tabBarRevision &+= 1
                let json = "{\"event\":\"selection_changed\",\"widget_id\":0,\"value\":\"\(tabValue)\",\"revision\":\(self.tabBarRevision)}"
                _ = IronsideControlPlane.dispatchNativeControlEventJson(handle, eventJson: json)
                self.renderFrameAndSync()
            }
        }
        observeLifecycleNotifications()
        metalView.ensureDisplayLinkRunning()
        #if DEBUG
        installDebugPreviewHostIfNeeded()
        #endif
    }

    public override func viewDidAppear(_ animated: Bool) { super.viewDidAppear(animated); metalView.ensureDisplayLinkRunning() }

    public override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        guard let handle = appHandle, view.bounds.width > 0, view.bounds.height > 0 else { return }
        let safe = view.safeAreaInsets
        _ = ironside_app_set_safe_area_insets(
            handle, Float(safe.top), Float(safe.right), Float(safe.bottom), Float(safe.left)
        )
        if ironside_app_state(handle) == 1 {
            metalView.attachSurface(handle: handle)
        } else if ironside_app_state(handle) == 2 {
            metalView.resizeSurface(handle: handle)
        }
        renderFrameAndSync()
        #if DEBUG
        previewHost?.sendViewportChanged()
        #endif
    }

    public override func traitCollectionDidChange(_ previousTraitCollection: UITraitCollection?) {
        super.traitCollectionDidChange(previousTraitCollection)
        if traitCollection.hasDifferentColorAppearance(comparedTo: previousTraitCollection) {
            systemCapabilities?.syncColorScheme(traitCollection: traitCollection)
            #if DEBUG
            previewHost?.sendViewportChanged()
            #endif
        }
    }

    public override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent?) {
        platformViewHost?.resignAllResponders()
        forwardTouches(touches, phase: 0)
        textInputBridge.syncFirstResponder(nativeControlFocused: platformViewHost?.hasFocusedNativeControl ?? false)
    }
    public override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent?) { forwardTouches(touches, phase: 1) }
    public override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent?) { forwardTouches(touches, phase: 2) }
    public override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent?) { forwardTouches(touches, phase: 3) }

    private func forwardTouches(_ touches: Set<UITouch>, phase: Int32) {
        #if DEBUG
        if let previewHost, previewHost.isConnected {
            let kind: PreviewPointerKind = phase == 0 ? .down : (phase == 1 ? .move : (phase == 2 ? .up : .cancel))
            for touch in touches {
                let pt = touch.location(in: view)
                let ptrId = UInt64(bitPattern: Int64(ObjectIdentifier(touch).hashValue))
                previewHost.enqueueInputEvent(.pointer(pointerId: ptrId, kind: kind, position: PreviewPoint(x: Float(pt.x), y: Float(pt.y))))
            }
            if phase != 1 { previewHost.flushInputBatchIfNeeded() }
            return
        }
        #endif
        guard let handle = appHandle else { return }
        let scale = Float(metalView.currentDisplayScale())
        let nowMs = UInt64(max(0.0, (CACurrentMediaTime() - clockStart) * 1000.0))
        var dirty = false
        for (idx, touch) in touches.enumerated() {
            let pt = touch.location(in: view)
            let (px, py) = (Float(pt.x) * scale, Float(pt.y) * scale)
            if touches.count == 1 && idx == 0 {
                if ironside_app_on_touch_at(handle, phase, px, py, nowMs) == 1 { dirty = true }
            } else {
                let ptrId = UInt64(bitPattern: Int64(ObjectIdentifier(touch).hashValue))
                if ironside_app_on_multi_touch(handle, ptrId, phase, px, py, nowMs) == 1 { dirty = true }
            }
        }
        if dirty { renderFrameAndSync() }
    }

    private func handleDisplayLinkTick() {
        #if DEBUG
        if let previewHost, previewHost.isConnected {
            previewHost.flushInputBatchIfNeeded()
            return
        }
        #endif
        guard let handle = appHandle, ironside_app_state(handle) == 2 else { return }
        let nowMs = UInt64(max(0.0, (CACurrentMediaTime() - clockStart) * 1000.0))
        let advanced = ironside_app_advance_time(handle, nowMs) == 1
        let synced = ironside_app_sync_if_dirty(handle) == 1
        if advanced || synced { renderFrameAndSync() }
    }

    private func renderFrameAndSync() {
        guard let handle = appHandle, ironside_app_state(handle) == 2 else { return }
        _ = ironside_app_render_frame(handle)
        platformViewHost?.syncFromEngine()
        glassTabBar?.setDrawerHidden(platformViewHost?.hasVisibleControls ?? false)
        accessibilityBridge?.refresh(handle: handle)
        setNeedsStatusBarAppearanceUpdate()
    }

    private func createAppHandle() -> OpaquePointer? {
        if let appName = registeredAppName, !appName.isEmpty,
           let ptr = IronsideControlPlane.createRegistered(name: appName) { return ptr }
        return IronsideControlPlane.createDefaultRegistered() ?? IronsideControlPlane.createTodoKernel()
    }

    private func observeLifecycleNotifications() {
        let nc = NotificationCenter.default
        nc.addObserver(self, selector: #selector(onResignActive), name: UIApplication.willResignActiveNotification, object: nil)
        nc.addObserver(self, selector: #selector(onBecomeActive), name: UIApplication.didBecomeActiveNotification, object: nil)
        nc.addObserver(self, selector: #selector(onEnterBackground), name: UIApplication.didEnterBackgroundNotification, object: nil)
        nc.addObserver(self, selector: #selector(onEnterForeground), name: UIApplication.willEnterForegroundNotification, object: nil)
    }

    @objc private func onResignActive() { metalView.setPaused(true) }
    @objc private func onBecomeActive() { guard let h = appHandle, ironside_app_state(h) == 2 else { return }; metalView.setPaused(false); renderFrameAndSync() }
    @objc private func onEnterBackground() { if let h = appHandle { metalView.enterBackground(handle: h) } }
    @objc private func onEnterForeground() { if let h = appHandle { metalView.resumeSurface(handle: h); renderFrameAndSync() } }
    deinit {
        #if DEBUG
        previewHost?.disconnect()
        #endif
        NotificationCenter.default.removeObserver(self)
        metalView.invalidate()
        platformViewHost?.destroyAll()
        if let handle = appHandle {
            _ = ironside_app_set_redraw_callback(handle, nil, nil, nil)
            _ = ironside_app_set_haptic_callback(handle, nil, nil, nil)
            ironside_app_destroy(handle)
        }
    }

    #if DEBUG
    private func installDebugPreviewHostIfNeeded() {
        let client = IronsidePreviewClient(hostViewController: self)
        client.onAssetReceived = { [weak self] keyObj, payload in
            self?.handlePreviewAsset(keyObj: keyObj, payload: payload)
        }
        client.onFrameReady = { [weak self] frame in
            self?.handlePreviewFrame(frame)
        }
        client.installDebugLauncherButton(in: view)
        previewHost = client
        if let envUri = ProcessInfo.processInfo.environment["IRONSIDE_PREVIEW_URI"], !envUri.isEmpty {
            client.connect(uriString: envUri)
        }
    }

    private func handlePreviewAsset(keyObj: [String: Any], payload: [String: Any]) {
        guard let payloadKind = payload["payload_kind"] as? String else { return }
        switch payloadKind {
        case "vector_graphic":
            guard let hash = (keyObj["content_hash"] as? NSNumber)?.uint64Value,
                  let dataObj = payload["data"],
                  let jsonData = try? JSONSerialization.data(withJSONObject: dataObj),
                  !jsonData.isEmpty
            else { return }
            jsonData.withUnsafeBytes { raw in
                guard let ptr = raw.bindMemory(to: UInt8.self).baseAddress else { return }
                _ = ironside_preview_register_vector_json(hash, ptr, jsonData.count)
            }
        case "image_rgba":
            guard let handle = appHandle,
                  let imageId = (keyObj["id"] as? NSNumber)?.uint64Value,
                  let width = (payload["width"] as? NSNumber)?.uint32Value,
                  let height = (payload["height"] as? NSNumber)?.uint32Value,
                  let b64 = payload["rgba_base64"] as? String,
                  let rgba = Data(base64Encoded: b64),
                  !rgba.isEmpty
            else { return }
            rgba.withUnsafeBytes { raw in
                guard let ptr = raw.bindMemory(to: UInt8.self).baseAddress else { return }
                _ = ironside_preview_upload_image_rgba(handle, imageId, width, height, ptr, rgba.count)
            }
        default:
            break
        }
    }

    private func handlePreviewFrame(_ frame: PreviewCoalescedFrame) {
        guard let handle = appHandle, ironside_app_state(handle) == 2 else { return }
        let startTime = CACurrentMediaTime()
        let wrapped: [String: Any] = [
            "scene": frame.sceneJson,
            "vector_refs": frame.vectorRefs,
        ]
        guard let payload = try? JSONSerialization.data(withJSONObject: wrapped), !payload.isEmpty else { return }
        let rc: Int32 = payload.withUnsafeBytes { raw in
            guard let ptr = raw.bindMemory(to: UInt8.self).baseAddress else { return -1 }
            return ironside_preview_render_scene_json(handle, ptr, payload.count)
        }
        if rc == 0, let client = previewHost {
            platformViewHost?.syncFromRemoteControls(frame.nativeControls, syncGuard: client.nativeSyncGuard)
            glassTabBar?.setDrawerHidden(platformViewHost?.hasVisibleControls ?? false)
            let gpuUs = UInt64(max(0.0, (CACurrentMediaTime() - startTime) * 1_000_000.0))
            client.reportFrameMetrics(frameSeq: frame.frameSeq, gpuFrameUs: gpuUs)
        }
    }
    #endif
}
