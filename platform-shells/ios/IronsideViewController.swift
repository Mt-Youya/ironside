import CoreText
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

private struct IronsideImeRectDto: Decodable {
    let x: Float
    let y: Float
    let width: Float
    let height: Float

    var cgRect: CGRect {
        CGRect(
            x: CGFloat(x),
            y: CGFloat(y),
            width: CGFloat(max(0.0, width)),
            height: CGFloat(max(0.0, height))
        )
    }
}

private struct IronsideImeContextDto: Decodable {
    let caretRect: IronsideImeRectDto
    let controlRect: IronsideImeRectDto
    let selectionRects: [IronsideImeRectDto]
    let textBefore: String
    let textAfter: String
    let selectedText: String?
    let composingText: String?
    let windowStartUtf16: Int
    let cursorUtf16Offset: Int
    let selectionUtf16Start: Int
    let selectionUtf16End: Int
    let composingUtf16Start: Int?
    let composingUtf16End: Int?

    enum CodingKeys: String, CodingKey {
        case caretRect = "caret_rect"
        case controlRect = "control_rect"
        case selectionRects = "selection_rects"
        case textBefore = "text_before"
        case textAfter = "text_after"
        case selectedText = "selected_text"
        case composingText = "composing_text"
        case windowStartUtf16 = "window_start_utf16"
        case cursorUtf16Offset = "cursor_utf16_offset"
        case selectionUtf16Start = "selection_utf16_start"
        case selectionUtf16End = "selection_utf16_end"
        case composingUtf16Start = "composing_utf16_start"
        case composingUtf16End = "composing_utf16_end"
    }

    var fullText: String { textBefore + textAfter }

    var windowUtf16Length: Int { fullText.utf16.count }

    func clampToWindowOffset(_ documentUtf16Offset: Int) -> Int {
        let relative = documentUtf16Offset - windowStartUtf16
        return max(0, min(relative, windowUtf16Length))
    }

    var localCursorUtf16Offset: Int {
        clampToWindowOffset(cursorUtf16Offset)
    }

    var localSelectionRange: (start: Int, end: Int) {
        let start = clampToWindowOffset(selectionUtf16Start)
        let end = max(start, clampToWindowOffset(selectionUtf16End))
        return (start, end)
    }

    var localComposingRange: (start: Int, end: Int)? {
        guard let compStart = composingUtf16Start,
              let compEnd = composingUtf16End,
              compEnd > compStart
        else { return nil }
        let start = clampToWindowOffset(compStart)
        let end = clampToWindowOffset(compEnd)
        guard end > start else { return nil }
        return (start, end)
    }
}

private final class IronsideTextSelectionRect: UITextSelectionRect {
    private let rectValue: CGRect
    private let startFlag: Bool
    private let endFlag: Bool

    init(rect: CGRect, containsStart: Bool, containsEnd: Bool) {
        self.rectValue = rect
        self.startFlag = containsStart
        self.endFlag = containsEnd
        super.init()
    }

    override var rect: CGRect { rectValue }
    override var writingDirection: NSWritingDirection { .natural }
    override var containsStart: Bool { startFlag }
    override var containsEnd: Bool { endFlag }
    override var isVertical: Bool { false }
}

private final class IronsideWeakHostToken {
    weak var controller: IronsideViewController?

    init(_ controller: IronsideViewController) {
        self.controller = controller
    }
}

private final class IronsideDisplayLinkProxy: NSObject {
    weak var controller: IronsideViewController?

    init(_ controller: IronsideViewController) {
        self.controller = controller
        super.init()
    }

    @objc func onTick(_ link: CADisplayLink) {
        guard let controller else {
            link.invalidate()
            return
        }
        controller.handleDisplayLinkTick()
    }
}

/// Thin iOS UIKit / Metal host shell backed by `IronsideAppHandle` (C-FFI).
///
/// Wires `CAMetalLayer` native GPU surface presentation, `CADisplayLink` timer/inertia ticks,
/// multi-touch forwarding, full `UITextInput` marked-text IME composition, live `UIAccessibility`
/// tree synchronization, UIKit haptic feedback, safe-area & soft-keyboard avoidance insets,
/// system dark/light trait sync, and deadlock-safe background Agent Kernel redraw wakeups.
public final class IronsideViewController: UIViewController, UITextInput {
    private let registeredAppName: String?
    private var appHandle: OpaquePointer?

    public init(registeredAppName: String? = nil) {
        self.registeredAppName = registeredAppName
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    public required init?(coder: NSCoder) {
        fatalError("init(coder:) is not supported; instantiate IronsideViewController programmatically")
    }
    private var metalLayer: CAMetalLayer?
    private var displayLink: CADisplayLink?
    private var accessibilityBridge: IronsideAccessibilityBridge?
    private let clockStart = CACurrentMediaTime()
    private let imeDecoder = JSONDecoder()

    // Lightweight IME composition buffer for UIKit `UITextInput` protocol queries.
    private var markedTextBuffer: String = ""
    private var selectedOffsetRange: NSRange = NSRange(location: 0, length: 0)

    public var markedTextStyle: [NSAttributedString.Key: Any]?
    public weak var inputDelegate: UITextInputDelegate?
    public lazy var tokenizer: UITextInputTokenizer = UITextInputStringTokenizer(textInput: self)

    public override var canBecomeFirstResponder: Bool { true }
    public var hasText: Bool {
        if let ctx = queryImeContext(maxBefore: 1, maxAfter: 1) {
            return !ctx.textBefore.isEmpty || !ctx.textAfter.isEmpty
                || !(ctx.composingText?.isEmpty ?? true)
        }
        return !markedTextBuffer.isEmpty
    }

    private func currentDisplayScale() -> CGFloat {
        if let scale = view.window?.windowScene?.screen.scale, scale > 0 {
            return scale
        }
        if let scene = UIApplication.shared.connectedScenes
            .compactMap({ $0 as? UIWindowScene })
            .first,
           scene.screen.scale > 0
        {
            return scene.screen.scale
        }
        let traitScale = traitCollection.displayScale
        return traitScale > 0 ? traitScale : 2.0
    }

    private static var didRegisterCoreTextFonts = false

    private static func registerSystemFontsViaCoreText() {
        guard !didRegisterCoreTextFonts else { return }
        didRegisterCoreTextFonts = true

        var seenUrls = Set<URL>()
        let registerFont: (CTFont) -> Void = { font in
            guard let url = CTFontCopyAttribute(font, kCTFontURLAttribute) as? URL,
                  seenUrls.insert(url).inserted,
                  let data = try? Data(contentsOf: url),
                  !data.isEmpty
            else { return }
            data.withUnsafeBytes { raw in
                guard let ptr = raw.bindMemory(to: UInt8.self).baseAddress else { return }
                _ = ironside_register_font_bytes(ptr, data.count)
            }
        }

        // Explicitly probe static Latin, CJK (STHeiti/Hiragino/Songti/PingFang), and symbol fonts.
        let namedFonts = [
            "HelveticaNeue",
            "STHeitiSC-Light",
            "STHeitiSC-Medium",
            "HiraginoSans-W3",
            "HiraKakuProN-W3",
            "STSongti-SC-Regular",
            "PingFangSC-Regular",
            "AppleSymbols",
        ]
        for name in namedFonts {
            registerFont(CTFontCreateWithName(name as CFString, 16.0, nil))
        }

        if let baseFont = CTFontCreateUIFontForLanguage(.system, 16.0, nil) {
            for sample in ["协同待办中文字体测试", "Hello 123", "❯✓☐☑×•"] {
                let cfSample = sample as CFString
                let resolved = CTFontCreateForString(
                    baseFont,
                    cfSample,
                    CFRange(location: 0, length: CFStringGetLength(cfSample))
                )
                registerFont(resolved)
            }
        }
    }

    public override func viewDidLoad() {
        super.viewDidLoad()
        Self.registerSystemFontsViaCoreText()
        view.isMultipleTouchEnabled = true
        view.isAccessibilityElement = false

        let layer = CAMetalLayer()
        layer.pixelFormat = .bgra8Unorm_srgb
        layer.framebufferOnly = false
        layer.contentsScale = currentDisplayScale()
        layer.frame = view.bounds
        view.layer.addSublayer(layer)
        metalLayer = layer

        let a11yBridge = IronsideAccessibilityBridge(hostView: view)
        a11yBridge.onDidDispatchAction = { [weak self] in
            self?.renderFrameAndSyncA11y()
        }
        accessibilityBridge = a11yBridge

        if let appName = registeredAppName, !appName.isEmpty {
            appHandle = withUtf8Bytes(appName) { ptr, count in
                ironside_app_create_registered(ptr, count)
            } ?? ironside_app_create_default_registered() ?? ironside_app_create_todo_kernel()
        } else {
            appHandle = ironside_app_create_default_registered() ?? ironside_app_create_todo_kernel()
        }
        a11yBridge.attach(handle: appHandle)
        installKernelRedrawCallback()
        installHapticCallback()
        syncColorScheme()

        let nc = NotificationCenter.default
        nc.addObserver(
            self,
            selector: #selector(handleWillResignActive),
            name: UIApplication.willResignActiveNotification,
            object: nil
        )
        nc.addObserver(
            self,
            selector: #selector(handleDidBecomeActive),
            name: UIApplication.didBecomeActiveNotification,
            object: nil
        )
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

        let proxy = IronsideDisplayLinkProxy(self)
        let link = CADisplayLink(target: proxy, selector: #selector(IronsideDisplayLinkProxy.onTick))
        if #available(iOS 15.0, *) {
            link.preferredFrameRateRange = CAFrameRateRange(
                minimum: 60,
                maximum: 120,
                preferred: 120
            )
        }
        link.add(to: .main, forMode: .common)
        displayLink = link
    }

    public override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        guard let handle = appHandle, let layer = metalLayer else { return }
        let scale = Float(currentDisplayScale())
        layer.contentsScale = CGFloat(scale)
        layer.frame = view.bounds

        let w = UInt32(max(1.0, (view.bounds.width * CGFloat(scale)).rounded()))
        let h = UInt32(max(1.0, (view.bounds.height * CGFloat(scale)).rounded()))
        layer.drawableSize = CGSize(width: CGFloat(w), height: CGFloat(h))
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

    public override func traitCollectionDidChange(_ previousTraitCollection: UITraitCollection?) {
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

    fileprivate func handleDisplayLinkTick() {
        guard let handle = appHandle else { return }
        let nowMs = currentTimestampMs()
        if ironside_app_advance_time(handle, nowMs) == 1 {
            renderFrameAndSyncA11y()
        } else {
            updateDisplayLinkPacing()
        }
    }

    private func updateDisplayLinkPacing() {
        guard let handle = appHandle, let link = displayLink else { return }
        let active = ironside_app_state(handle) == 2
        let hasDeadline = ironside_app_next_deadline_ms(handle) >= 0
        link.isPaused = !(active && hasDeadline)
    }

    private func currentTimestampMs() -> UInt64 {
        UInt64(max(0.0, (CACurrentMediaTime() - clockStart) * 1000.0))
    }

    private func renderFrameAndSyncA11y() {
        guard let handle = appHandle else { return }
        _ = ironside_app_render_frame(handle)
        accessibilityBridge?.refresh(handle: handle)
        updateDisplayLinkPacing()
    }

    private func queryImeCaretRect() -> CGRect? {
        guard let handle = appHandle else { return nil }
        var x: Float = 0
        var y: Float = 0
        var w: Float = 0
        var h: Float = 0
        guard ironside_app_ime_caret_rect(handle, &x, &y, &w, &h) == 1 else {
            return nil
        }
        return CGRect(
            x: CGFloat(x),
            y: CGFloat(y),
            width: CGFloat(max(1.0, w)),
            height: CGFloat(max(1.0, h))
        )
    }

    private func queryImeContext(maxBefore: Int = 256, maxAfter: Int = 256) -> IronsideImeContextDto? {
        guard let handle = appHandle,
              let raw = ironside_app_ime_text_context_json(
                  handle,
                  max(0, maxBefore),
                  max(0, maxAfter)
              )
        else { return nil }
        defer { ironside_string_free(raw) }
        guard let data = String(cString: raw).data(using: .utf8) else { return nil }
        return try? imeDecoder.decode(IronsideImeContextDto.self, from: data)
    }

    private func currentDocumentText() -> String {
        queryImeContext()?.fullText ?? markedTextBuffer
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

    public override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent?) {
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

    public override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent?) {
        forwardTouches(touches, phase: 1)
    }

    public override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent?) {
        forwardTouches(touches, phase: 2)
    }

    public override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent?) {
        forwardTouches(touches, phase: 3)
    }

    private func forwardTouches(_ touches: Set<UITouch>, phase: Int32) {
        guard let handle = appHandle else { return }
        let scale = Float(currentDisplayScale())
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

    public func insertText(_ text: String) {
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

    public func deleteBackward() {
        guard let handle = appHandle else { return }
        inputDelegate?.textWillChange(self)
        _ = ironside_app_backspace(handle)
        inputDelegate?.textDidChange(self)
        renderFrameAndSyncA11y()
    }

    public var markedTextRange: UITextRange? {
        if let ctx = queryImeContext() {
            if let comp = ctx.localComposingRange {
                return IronsideTextRange(startOffset: comp.start, endOffset: comp.end)
            }
            if !markedTextBuffer.isEmpty {
                let end = ctx.localCursorUtf16Offset
                let start = max(0, end - markedTextBuffer.utf16.count)
                return IronsideTextRange(startOffset: start, endOffset: end)
            }
            return nil
        }
        guard !markedTextBuffer.isEmpty else { return nil }
        return IronsideTextRange(startOffset: 0, endOffset: markedTextBuffer.utf16.count)
    }

    public var selectedTextRange: UITextRange? {
        get {
            if let ctx = queryImeContext() {
                let sel = ctx.localSelectionRange
                return IronsideTextRange(
                    startOffset: sel.start,
                    endOffset: sel.end
                )
            }
            return IronsideTextRange(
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

    public func setMarkedText(_ markedText: String?, selectedRange: NSRange) {
        guard let handle = appHandle else { return }
        inputDelegate?.textWillChange(self)
        let text = markedText ?? ""
        markedTextBuffer = text

        let utf16 = text.utf16
        let utf16Len = utf16.count
        let clampedStart = max(0, min(selectedRange.location, utf16Len))
        let clampedEnd = max(clampedStart, min(clampedStart + max(0, selectedRange.length), utf16Len))
        selectedOffsetRange = NSRange(location: clampedStart, length: clampedEnd - clampedStart)
        let startIdx = utf16.index(utf16.startIndex, offsetBy: clampedStart)
        let endIdx = utf16.index(utf16.startIndex, offsetBy: clampedEnd)
        let prefixStart = String(utf16[..<startIdx])
            ?? String(decoding: utf16[..<startIdx], as: UTF16.self)
        let prefixEnd = String(utf16[..<endIdx])
            ?? String(decoding: utf16[..<endIdx], as: UTF16.self)
        let cursorStart = Int32(prefixStart.utf8.count)
        let cursorEnd = Int32(prefixEnd.utf8.count)

        withUtf8Bytes(text) { ptr, count in
            _ = ironside_app_on_ime_preedit(handle, ptr, count, cursorStart, cursorEnd)
        }
        inputDelegate?.textDidChange(self)
        renderFrameAndSyncA11y()
    }

    public func unmarkText() {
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

    public func text(in range: UITextRange) -> String? {
        guard let r = range as? IronsideTextRange else { return nil }
        let doc = currentDocumentText()
        let utf16 = doc.utf16
        let len = utf16.count
        let s = max(0, min(r.startOffset, len))
        let e = max(s, min(r.endOffset, len))
        let startIdx = utf16.index(utf16.startIndex, offsetBy: s)
        let endIdx = utf16.index(utf16.startIndex, offsetBy: e)
        return String(utf16[startIdx..<endIdx])
            ?? String(decoding: utf16[startIdx..<endIdx], as: UTF16.self)
    }

    public func replace(_ range: UITextRange, withText text: String) {
        insertText(text)
    }

    public var beginningOfDocument: UITextPosition { IronsideTextPosition(offset: 0) }
    public var endOfDocument: UITextPosition { IronsideTextPosition(offset: currentDocumentText().utf16.count) }

    public func textRange(from fromPosition: UITextPosition, to toPosition: UITextPosition) -> UITextRange? {
        guard let from = fromPosition as? IronsideTextPosition,
              let to = toPosition as? IronsideTextPosition
        else { return nil }
        return IronsideTextRange(startOffset: from.offset, endOffset: to.offset)
    }

    public func position(from position: UITextPosition, offset: Int) -> UITextPosition? {
        guard let pos = position as? IronsideTextPosition else { return nil }
        let next = pos.offset + offset
        let maxLen = currentDocumentText().utf16.count
        guard next >= 0 && next <= maxLen else { return nil }
        return IronsideTextPosition(offset: next)
    }

    public func position(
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

    public func compare(_ position: UITextPosition, to other: UITextPosition) -> ComparisonResult {
        let lhs = (position as? IronsideTextPosition)?.offset ?? 0
        let rhs = (other as? IronsideTextPosition)?.offset ?? 0
        if lhs < rhs { return .orderedAscending }
        if lhs > rhs { return .orderedDescending }
        return .orderedSame
    }

    public func offset(from: UITextPosition, to toPosition: UITextPosition) -> Int {
        let lhs = (from as? IronsideTextPosition)?.offset ?? 0
        let rhs = (toPosition as? IronsideTextPosition)?.offset ?? 0
        return rhs - lhs
    }

    public func position(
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

    public func characterRange(
        byExtending position: UITextPosition,
        in direction: UITextLayoutDirection
    ) -> UITextRange? {
        guard let pos = position as? IronsideTextPosition else { return nil }
        switch direction {
        case .left, .up:
            return IronsideTextRange(startOffset: 0, endOffset: pos.offset)
        case .right, .down:
            return IronsideTextRange(startOffset: pos.offset, endOffset: currentDocumentText().utf16.count)
        @unknown default:
            return IronsideTextRange(startOffset: pos.offset, endOffset: pos.offset)
        }
    }

    public func baseWritingDirection(
        for position: UITextPosition,
        in direction: UITextStorageDirection
    ) -> NSWritingDirection {
        .natural
    }

    public func setBaseWritingDirection(_ writingDirection: NSWritingDirection, for range: UITextRange) {}

    public func firstRect(for range: UITextRange) -> CGRect {
        if let ctx = queryImeContext(maxBefore: 0, maxAfter: 0) {
            if let firstSel = ctx.selectionRects.first {
                return firstSel.cgRect
            }
            return ctx.caretRect.cgRect
        }
        return queryImeCaretRect() ?? .zero
    }

    public func caretRect(for position: UITextPosition) -> CGRect {
        queryImeCaretRect() ?? .zero
    }

    public func selectionRects(for range: UITextRange) -> [UITextSelectionRect] {
        guard let ctx = queryImeContext(maxBefore: 0, maxAfter: 0),
              !ctx.selectionRects.isEmpty
        else { return [] }
        let lastIndex = ctx.selectionRects.count - 1
        return ctx.selectionRects.enumerated().map { idx, dto in
            IronsideTextSelectionRect(
                rect: dto.cgRect,
                containsStart: idx == 0,
                containsEnd: idx == lastIndex
            )
        }
    }

    public func closestPosition(to point: CGPoint) -> UITextPosition? {
        if let ctx = queryImeContext() {
            return IronsideTextPosition(offset: ctx.localCursorUtf16Offset)
        }
        return endOfDocument
    }

    public func closestPosition(to point: CGPoint, within range: UITextRange) -> UITextPosition? {
        range.end
    }

    public func characterRange(at point: CGPoint) -> UITextRange? {
        if let ctx = queryImeContext() {
            let sel = ctx.localSelectionRange
            return IronsideTextRange(
                startOffset: sel.start,
                endOffset: sel.end
            )
        }
        return IronsideTextRange(startOffset: 0, endOffset: currentDocumentText().utf16.count)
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
        let rc = ironside_app_set_redraw_callback(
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
        if rc != 0 {
            Unmanaged<IronsideWeakHostToken>.fromOpaque(context).release()
        }
    }

    private func installHapticCallback() {
        guard let handle = appHandle else { return }
        let context = Unmanaged.passRetained(IronsideWeakHostToken(self)).toOpaque()
        let rc = ironside_app_set_haptic_callback(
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
        if rc != 0 {
            Unmanaged<IronsideWeakHostToken>.fromOpaque(context).release()
        }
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

    @objc private func handleWillResignActive() {
        displayLink?.isPaused = true
    }

    @objc private func handleDidBecomeActive() {
        guard let handle = appHandle, ironside_app_state(handle) == 2 else { return }
        displayLink?.isPaused = false
        renderFrameAndSyncA11y()
    }

    @objc private func handleDidEnterBackground() {
        guard let handle = appHandle else { return }
        displayLink?.isPaused = true
        _ = ironside_app_on_background(handle)
    }

    @objc private func handleWillEnterForeground() {
        guard let handle = appHandle, let layer = metalLayer else { return }
        let scale = Float(currentDisplayScale())
        let w = UInt32(max(1.0, (view.bounds.width * CGFloat(scale)).rounded()))
        let h = UInt32(max(1.0, (view.bounds.height * CGFloat(scale)).rounded()))
        layer.contentsScale = CGFloat(scale)
        layer.frame = view.bounds
        layer.drawableSize = CGSize(width: CGFloat(w), height: CGFloat(h))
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
