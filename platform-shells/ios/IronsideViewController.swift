import QuartzCore
import UIKit
#if canImport(CIronsideBridge)
import CIronsideBridge
#endif

// MARK: - UITextInput Position & Range Helpers

final class IronsideTextPosition: UITextPosition {
    let offset: Int

    init(offset: Int) {
        self.offset = max(0, offset)
        super.init()
    }
}

final class IronsideTextRange: UITextRange {
    let startOffset: Int
    let endOffset: Int

    init(startOffset: Int, endOffset: Int) {
        self.startOffset = max(0, min(startOffset, endOffset))
        self.endOffset = max(self.startOffset, endOffset)
        super.init()
    }

    override var start: UITextPosition { IronsideTextPosition(offset: startOffset) }
    override var end: UITextPosition { IronsideTextPosition(offset: endOffset) }
    override var isEmpty: Bool { startOffset == endOffset }
}

private final class IronsideWeakHostToken {
    weak var controller: IronsideViewController?

    init(_ controller: IronsideViewController) {
        self.controller = controller
    }
}

/// Thin iOS UIKit / Metal host shell backed by `IronsideAppHandle` (C-FFI).
///
/// Wires `CAMetalLayer` native GPU surface presentation, `CADisplayLink` timer/inertia ticks,
/// multi-touch forwarding, full `UITextInput` marked-text IME composition, live `UIAccessibility`
/// tree synchronization, UIKit haptic feedback, safe-area & soft-keyboard avoidance insets,
/// system dark/light trait sync, and deadlock-safe background Agent Kernel redraw wakeups.
final class IronsideViewController: UIViewController, UITextInput {
    private var appHandle: OpaquePointer?
    private var metalLayer: CAMetalLayer?
    private var displayLink: CADisplayLink?
    private var accessibilityBridge: IronsideAccessibilityBridge?
    private let clockStart = CACurrentMediaTime()

    // Lightweight IME composition buffer for UIKit `UITextInput` protocol queries.
    private var markedTextBuffer: String = ""
    private var selectedOffsetRange: NSRange = NSRange(location: 0, length: 0)

    var markedTextStyle: [NSAttributedString.Key: Any]?
    weak var inputDelegate: UITextInputDelegate?
    lazy var tokenizer: UITextInputTokenizer = UITextInputStringTokenizer(textInput: self)

    override var canBecomeFirstResponder: Bool { true }
    var hasText: Bool { true }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.isMultipleTouchEnabled = true
        view.isAccessibilityElement = false

        let layer = CAMetalLayer()
        layer.contentsScale = UIScreen.main.scale
        layer.frame = view.bounds
        view.layer.addSublayer(layer)
        metalLayer = layer

        let a11yBridge = IronsideAccessibilityBridge(hostView: view)
        a11yBridge.onDidDispatchAction = { [weak self] in
            self?.renderFrameAndSyncA11y()
        }
        accessibilityBridge = a11yBridge

        appHandle = ironside_app_create_todo_kernel()
        a11yBridge.attach(handle: appHandle)
        installKernelRedrawCallback()
        installHapticCallback()
        syncColorScheme()

        let nc = NotificationCenter.default
        nc.addObserver(
            self,
            selector: #selector(handleDidEnterBackground),
            name: UIApplication.didEnterBackgroundNotification,
            object: nil
        )
        nc.addObserver(
            self,
            selector: #selector(handleWillEnterForeground),
            name: UIApplication.willEnterForegroundNotification,
            object: nil
        )
        nc.addObserver(
            self,
            selector: #selector(handleKeyboardFrameChange(_:)),
            name: UIResponder.keyboardWillChangeFrameNotification,
            object: nil
        )
        nc.addObserver(
            self,
            selector: #selector(handleKeyboardWillHide),
            name: UIResponder.keyboardWillHideNotification,
            object: nil
        )

        let link = CADisplayLink(target: self, selector: #selector(handleDisplayLinkTick))
        link.add(to: .main, forMode: .common)
        displayLink = link
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        guard let handle = appHandle, let layer = metalLayer else { return }
        let scale = Float(UIScreen.main.scale)
        layer.contentsScale = CGFloat(scale)
        layer.frame = view.bounds

        let w = UInt32(max(1.0, view.bounds.width * CGFloat(scale)))
        let h = UInt32(max(1.0, view.bounds.height * CGFloat(scale)))
        let insets = view.safeAreaInsets
        _ = ironside_app_set_safe_area_insets(
            handle,
            Float(insets.top),
            Float(insets.right),
            Float(insets.bottom),
            Float(insets.left)
        )

        if ironside_app_state(handle) == 1 {
            let layerPtr = Unmanaged.passUnretained(layer).toOpaque()
            if ironside_app_attach_native_surface(handle, layerPtr, w, h, scale) != 0 {
                _ = ironside_app_attach_headless(handle, w, h, scale)
            }
        } else {
            _ = ironside_app_resize(handle, w, h, scale)
        }
        renderFrameAndSyncA11y()
    }

    override func traitCollectionDidChange(_ previousTraitCollection: UITraitCollection?) {
        super.traitCollectionDidChange(previousTraitCollection)
        syncColorScheme()
    }

    private func syncColorScheme() {
        guard let handle = appHandle else { return }
        let isDark: Int32 = traitCollection.userInterfaceStyle == .dark ? 1 : 0
        if ironside_app_set_system_color_scheme(handle, isDark) == 1 {
            renderFrameAndSyncA11y()
        }
    }

    @objc private func handleDisplayLinkTick() {
        guard let handle = appHandle else { return }
        let nowMs = currentTimestampMs()
        if ironside_app_advance_time(handle, nowMs) == 1 {
            renderFrameAndSyncA11y()
        }
    }

    private func currentTimestampMs() -> UInt64 {
        UInt64(max(0.0, (CACurrentMediaTime() - clockStart) * 1000.0))
    }

    private func renderFrameAndSyncA11y() {
        guard let handle = appHandle else { return }
        _ = ironside_app_render_frame(handle)
        accessibilityBridge?.refresh(handle: handle)
    }

    private func withUtf8Bytes<R>(_ string: String, _ body: (UnsafePointer<UInt8>?, Int) -> R) -> R {
        let bytes = Array(string.utf8)
        if bytes.isEmpty {
            return body(nil, 0)
        }
        return bytes.withUnsafeBufferPointer { buf in
            body(buf.baseAddress, buf.count)
        }
    }

    // MARK: - Multi-Touch Forwarding

    override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent?) {
        forwardTouches(touches, phase: 0)
        syncFirstResponderWithSoftKeyboard()
    }

    private func syncFirstResponderWithSoftKeyboard() {
        guard let handle = appHandle else { return }
        if ironside_app_soft_keyboard_visible(handle) == 1 {
            if !isFirstResponder {
                _ = becomeFirstResponder()
            }
        } else if isFirstResponder {
            _ = resignFirstResponder()
        }
    }

    override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent?) {
        forwardTouches(touches, phase: 1)
    }

    override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent?) {
        forwardTouches(touches, phase: 2)
    }

    override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent?) {
        forwardTouches(touches, phase: 3)
    }

    private func forwardTouches(_ touches: Set<UITouch>, phase: Int32) {
        guard let handle = appHandle else { return }
        let scale = Float(UIScreen.main.scale)
        let nowMs = currentTimestampMs()
        var dirty = false
        for (idx, touch) in touches.enumerated() {
            let pt = touch.location(in: view)
            let px = Float(pt.x) * scale
            let py = Float(pt.y) * scale
            if touches.count == 1 && idx == 0 {
                if ironside_app_on_touch_at(handle, phase, px, py, nowMs) == 1 {
                    dirty = true
                }
            } else {
                let ptrId = UInt64(bitPattern: Int64(ObjectIdentifier(touch).hashValue))
                if ironside_app_on_multi_touch(handle, ptrId, phase, px, py, nowMs) == 1 {
                    dirty = true
                }
            }
        }
        if dirty {
            renderFrameAndSyncA11y()
        }
    }

    // MARK: - UITextInput & Soft Keyboard / IME Composition

    func insertText(_ text: String) {
        guard let handle = appHandle else { return }
        inputDelegate?.textWillChange(self)
        markedTextBuffer = ""
        selectedOffsetRange = NSRange(location: 0, length: 0)
        if text == "\n" || text == "\r" {
            _ = ironside_app_submit(handle)
        } else {
            withUtf8Bytes(text) { ptr, count in
                _ = ironside_app_text_input(handle, ptr, count)
            }
        }
        inputDelegate?.textDidChange(self)
        renderFrameAndSyncA11y()
    }

    func deleteBackward() {
        guard let handle = appHandle else { return }
        inputDelegate?.textWillChange(self)
        _ = ironside_app_backspace(handle)
        inputDelegate?.textDidChange(self)
        renderFrameAndSyncA11y()
    }

    var markedTextRange: UITextRange? {
        guard !markedTextBuffer.isEmpty else { return nil }
        return IronsideTextRange(startOffset: 0, endOffset: markedTextBuffer.utf16.count)
    }

    var selectedTextRange: UITextRange? {
        get {
            IronsideTextRange(
                startOffset: selectedOffsetRange.location,
                endOffset: selectedOffsetRange.location + selectedOffsetRange.length
            )
        }
        set {
            inputDelegate?.selectionWillChange(self)
            if let range = newValue as? IronsideTextRange {
                selectedOffsetRange = NSRange(
                    location: range.startOffset,
                    length: max(0, range.endOffset - range.startOffset)
                )
            } else {
                selectedOffsetRange = NSRange(location: 0, length: 0)
            }
            inputDelegate?.selectionDidChange(self)
        }
    }

    func setMarkedText(_ markedText: String?, selectedRange: NSRange) {
        guard let handle = appHandle else { return }
        inputDelegate?.textWillChange(self)
        let text = markedText ?? ""
        markedTextBuffer = text

        let utf16Len = text.utf16.count
        let clampedStart = max(0, min(selectedRange.location, utf16Len))
        let clampedEnd = max(clampedStart, min(clampedStart + max(0, selectedRange.length), utf16Len))
        selectedOffsetRange = NSRange(location: clampedStart, length: clampedEnd - clampedStart)
        let startIdx = String.Index(utf16Offset: clampedStart, in: text)
        let endIdx = String.Index(utf16Offset: clampedEnd, in: text)
        let cursorStart = Int32(text[..<startIdx].utf8.count)
        let cursorEnd = Int32(text[..<endIdx].utf8.count)

        withUtf8Bytes(text) { ptr, count in
            _ = ironside_app_on_ime_preedit(handle, ptr, count, cursorStart, cursorEnd)
        }
        inputDelegate?.textDidChange(self)
        renderFrameAndSyncA11y()
    }

    func unmarkText() {
        guard let handle = appHandle else { return }
        inputDelegate?.textWillChange(self)
        markedTextBuffer = ""
        selectedOffsetRange = NSRange(location: 0, length: 0)
        _ = ironside_app_on_ime_preedit(handle, nil, 0, -1, -1)
        inputDelegate?.textDidChange(self)
        renderFrameAndSyncA11y()
    }

    func updateImePreedit(_ text: String, cursorStart: Int32, cursorEnd: Int32) {
        guard let handle = appHandle else { return }
        markedTextBuffer = text
        withUtf8Bytes(text) { ptr, count in
            _ = ironside_app_on_ime_preedit(handle, ptr, count, cursorStart, cursorEnd)
        }
        renderFrameAndSyncA11y()
    }

    func text(in range: UITextRange) -> String? {
        guard let r = range as? IronsideTextRange else { return nil }
        let len = markedTextBuffer.utf16.count
        let s = max(0, min(r.startOffset, len))
        let e = max(s, min(r.endOffset, len))
        let startIdx = String.Index(utf16Offset: s, in: markedTextBuffer)
        let endIdx = String.Index(utf16Offset: e, in: markedTextBuffer)
        return String(markedTextBuffer[startIdx..<endIdx])
    }

    func replace(_ range: UITextRange, withText text: String) {
        insertText(text)
    }

    var beginningOfDocument: UITextPosition { IronsideTextPosition(offset: 0) }
    var endOfDocument: UITextPosition { IronsideTextPosition(offset: markedTextBuffer.utf16.count) }

    func textRange(from fromPosition: UITextPosition, to toPosition: UITextPosition) -> UITextRange? {
        guard let from = fromPosition as? IronsideTextPosition,
              let to = toPosition as? IronsideTextPosition
        else { return nil }
        return IronsideTextRange(startOffset: from.offset, endOffset: to.offset)
    }

    func position(from position: UITextPosition, offset: Int) -> UITextPosition? {
        guard let pos = position as? IronsideTextPosition else { return nil }
        let next = pos.offset + offset
        guard next >= 0 && next <= markedTextBuffer.utf16.count else { return nil }
        return IronsideTextPosition(offset: next)
    }

    func position(
        from position: UITextPosition,
        in direction: UITextLayoutDirection,
        offset: Int
    ) -> UITextPosition? {
        switch direction {
        case .left, .up:
            return self.position(from: position, offset: -offset)
        case .right, .down:
            return self.position(from: position, offset: offset)
        @unknown default:
            return position
        }
    }

    func compare(_ position: UITextPosition, to other: UITextPosition) -> ComparisonResult {
        let lhs = (position as? IronsideTextPosition)?.offset ?? 0
        let rhs = (other as? IronsideTextPosition)?.offset ?? 0
        if lhs < rhs { return .orderedAscending }
        if lhs > rhs { return .orderedDescending }
        return .orderedSame
    }

    func offset(from: UITextPosition, to toPosition: UITextPosition) -> Int {
        let lhs = (from as? IronsideTextPosition)?.offset ?? 0
        let rhs = (toPosition as? IronsideTextPosition)?.offset ?? 0
        return rhs - lhs
    }

    func position(
        within range: UITextRange,
        farthestIn direction: UITextLayoutDirection
    ) -> UITextPosition? {
        guard let r = range as? IronsideTextRange else { return nil }
        switch direction {
        case .left, .up:
            return IronsideTextPosition(offset: r.startOffset)
        case .right, .down:
            return IronsideTextPosition(offset: r.endOffset)
        @unknown default:
            return r.end
        }
    }

    func characterRange(
        byExtending position: UITextPosition,
        in direction: UITextLayoutDirection
    ) -> UITextRange? {
        guard let pos = position as? IronsideTextPosition else { return nil }
        switch direction {
        case .left, .up:
            return IronsideTextRange(startOffset: 0, endOffset: pos.offset)
        case .right, .down:
            return IronsideTextRange(startOffset: pos.offset, endOffset: markedTextBuffer.utf16.count)
        @unknown default:
            return IronsideTextRange(startOffset: pos.offset, endOffset: pos.offset)
        }
    }

    func baseWritingDirection(
        for position: UITextPosition,
        in direction: UITextStorageDirection
    ) -> NSWritingDirection {
        .natural
    }

    func setBaseWritingDirection(_ writingDirection: NSWritingDirection, for range: UITextRange) {}

    func firstRect(for range: UITextRange) -> CGRect {
        CGRect(x: 0, y: 0, width: 2, height: 20)
    }

    func caretRect(for position: UITextPosition) -> CGRect {
        CGRect(x: 0, y: 0, width: 2, height: 20)
    }

    func selectionRects(for range: UITextRange) -> [UITextSelectionRect] {
        []
    }

    func closestPosition(to point: CGPoint) -> UITextPosition? {
        endOfDocument
    }

    func closestPosition(to point: CGPoint, within range: UITextRange) -> UITextPosition? {
        range.end
    }

    func characterRange(at point: CGPoint) -> UITextRange? {
        IronsideTextRange(startOffset: 0, endOffset: markedTextBuffer.utf16.count)
    }

    @objc private func handleKeyboardFrameChange(_ note: Notification) {
        guard let handle = appHandle,
              let rect = note.userInfo?[UIResponder.keyboardFrameEndUserInfoKey] as? CGRect
        else { return }
        _ = ironside_app_set_soft_keyboard_height(handle, Float(rect.height))
        renderFrameAndSyncA11y()
    }

    @objc private func handleKeyboardWillHide() {
        guard let handle = appHandle else { return }
        _ = ironside_app_set_soft_keyboard_height(handle, 0.0)
        renderFrameAndSyncA11y()
    }

    // MARK: - Background Agent Kernel Redraw, Haptics & Approvals

    private func installKernelRedrawCallback() {
        guard let handle = appHandle else { return }
        let context = Unmanaged.passRetained(IronsideWeakHostToken(self)).toOpaque()
        _ = ironside_app_set_redraw_callback(
            handle,
            { userData in
                guard let userData else { return }
                let token = Unmanaged<IronsideWeakHostToken>.fromOpaque(userData).takeUnretainedValue()
                DispatchQueue.main.async { [weak token] in
                    token?.controller?.handleKernelRedrawOnMainThread()
                }
            },
            context,
            { userData in
                guard let userData else { return }
                Unmanaged<IronsideWeakHostToken>.fromOpaque(userData).release()
            }
        )
    }

    private func installHapticCallback() {
        guard let handle = appHandle else { return }
        let context = Unmanaged.passRetained(IronsideWeakHostToken(self)).toOpaque()
        _ = ironside_app_set_haptic_callback(
            handle,
            { kindCode, userData in
                guard let userData else { return }
                let token = Unmanaged<IronsideWeakHostToken>.fromOpaque(userData).takeUnretainedValue()
                DispatchQueue.main.async { [weak token] in
                    token?.controller?.triggerPlatformHaptic(kindCode: kindCode)
                }
            },
            context,
            { userData in
                guard let userData else { return }
                Unmanaged<IronsideWeakHostToken>.fromOpaque(userData).release()
            }
        )
    }

    private func triggerPlatformHaptic(kindCode: Int32) {
        switch kindCode {
        case 0:
            let gen = UIImpactFeedbackGenerator(style: .light)
            gen.impactOccurred()
        case 1:
            let gen = UIImpactFeedbackGenerator(style: .medium)
            gen.impactOccurred()
        case 2:
            let gen = UIImpactFeedbackGenerator(style: .heavy)
            gen.impactOccurred()
        case 3:
            let gen = UISelectionFeedbackGenerator()
            gen.selectionChanged()
        case 4:
            let gen = UINotificationFeedbackGenerator()
            gen.notificationOccurred(.success)
        case 5:
            let gen = UINotificationFeedbackGenerator()
            gen.notificationOccurred(.warning)
        case 6:
            let gen = UINotificationFeedbackGenerator()
            gen.notificationOccurred(.error)
        default:
            break
        }
    }

    private func handleKernelRedrawOnMainThread() {
        guard let handle = appHandle, ironside_app_state(handle) == 2 else { return }
        if ironside_app_sync_kernel(handle) == 1 {
            renderFrameAndSyncA11y()
        }
    }

    func readPendingApprovalsJson() -> String? {
        guard let handle = appHandle,
              let raw = ironside_app_pending_approvals_json(handle)
        else { return nil }
        defer { ironside_string_free(raw) }
        return String(cString: raw)
    }

    func decideApproval(id: UInt64, approve: Bool, reason: String = "") -> Bool {
        guard let handle = appHandle else { return false }
        let rc = withUtf8Bytes(reason) { ptr, count -> Int32 in
            ironside_app_decide_approval(handle, id, approve ? 1 : 0, ptr, count)
        }
        if rc == 0 {
            renderFrameAndSyncA11y()
        }
        return rc == 0
    }

    // MARK: - Lifecycle

    @objc private func handleDidEnterBackground() {
        guard let handle = appHandle else { return }
        displayLink?.isPaused = true
        _ = ironside_app_on_background(handle)
    }

    @objc private func handleWillEnterForeground() {
        guard let handle = appHandle, let layer = metalLayer else { return }
        let scale = Float(UIScreen.main.scale)
        let w = UInt32(max(1.0, view.bounds.width * CGFloat(scale)))
        let h = UInt32(max(1.0, view.bounds.height * CGFloat(scale)))
        let layerPtr = Unmanaged.passUnretained(layer).toOpaque()
        if ironside_app_resume_native_surface(handle, layerPtr, w, h, scale) != 0 {
            _ = ironside_app_resume_headless(handle, w, h, scale)
        }
        displayLink?.isPaused = false
        renderFrameAndSyncA11y()
    }

    deinit {
        NotificationCenter.default.removeObserver(self)
        displayLink?.invalidate()
        if let handle = appHandle {
            _ = ironside_app_set_redraw_callback(handle, nil, nil, nil)
            _ = ironside_app_set_haptic_callback(handle, nil, nil, nil)
            ironside_app_destroy(handle)
        }
    }
}
