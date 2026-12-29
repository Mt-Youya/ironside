import UIKit
#if canImport(CIronsideBridge)
import CIronsideBridge
#endif

final class IronsideTextPosition: UITextPosition {
    let offset: Int
    init(offset: Int) { self.offset = max(0, offset); super.init() }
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

private final class IronsideTextSelectionRect: UITextSelectionRect {
    private let rectValue: CGRect
    private let startFlag: Bool
    private let endFlag: Bool
    init(rect: CGRect, containsStart: Bool, containsEnd: Bool) {
        self.rectValue = rect; self.startFlag = containsStart; self.endFlag = containsEnd; super.init()
    }
    override var rect: CGRect { rectValue }
    override var writingDirection: NSWritingDirection { .natural }
    override var containsStart: Bool { startFlag }
    override var containsEnd: Bool { endFlag }
    override var isVertical: Bool { false }
}

/// Dedicated transparent pass-through `UIView` responder backing `UITextInput` for GPU-drawn
/// text inputs, preserving Liquid Glass globe/dictation dock visibility, CJK candidate commit,
/// dynamic keyboard/return-key types, and native `UIEditMenuInteraction`.
final class IronsideTextInputBridge: UIView, UITextInput {
    var appHandle: OpaquePointer?
    var onDidMutate: (() -> Void)?

    var markedTextStyle: [NSAttributedString.Key: Any]?
    weak var inputDelegate: UITextInputDelegate?
    lazy var tokenizer: UITextInputTokenizer = UITextInputStringTokenizer(textInput: self)

    var keyboardType: UIKeyboardType = .default
    var keyboardAppearance: UIKeyboardAppearance = .default
    var returnKeyType: UIReturnKeyType = .done
    var isSecureTextEntry: Bool = false
    var autocapitalizationType: UITextAutocapitalizationType = .none
    var autocorrectionType: UITextAutocorrectionType = .default
    var spellCheckingType: UITextSpellCheckingType = .default

    override var textInputContextIdentifier: String? { "ai.yundu.ironside.textinput" }
    var textInputView: UIView { self }

    private var markedTextBuffer: String = ""
    private var selectedOffsetRange: NSRange = NSRange(location: 0, length: 0)
    private var editMenuStorage: AnyObject?

    override init(frame: CGRect) {
        super.init(frame: frame)
        backgroundColor = .clear
        isOpaque = false
        isUserInteractionEnabled = false
        isAccessibilityElement = false
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not supported")
    }

    func installEditMenu(on hostView: UIView) {
        if #available(iOS 16.0, *) {
            let menu = UIEditMenuInteraction(delegate: nil)
            hostView.addInteraction(menu)
            editMenuStorage = menu
            let longPress = UILongPressGestureRecognizer(
                target: self,
                action: #selector(handleLongPress(_:))
            )
            longPress.minimumPressDuration = 0.5
            longPress.cancelsTouchesInView = false
            hostView.addGestureRecognizer(longPress)
        }
    }

    func configureKeyboard(kind: IronsideKeyboardKind, returnKey: IronsideReturnKeyKind) {
        let nextKb: UIKeyboardType
        let nextSecure: Bool
        switch kind {
        case .email: (nextKb, nextSecure) = (.emailAddress, false)
        case .url: (nextKb, nextSecure) = (.URL, false)
        case .number: (nextKb, nextSecure) = (.numberPad, false)
        case .decimal: (nextKb, nextSecure) = (.decimalPad, false)
        case .phone: (nextKb, nextSecure) = (.phonePad, false)
        case .password: (nextKb, nextSecure) = (.default, true)
        case .standard: (nextKb, nextSecure) = (.default, false)
        }
        let nextRet: UIReturnKeyType
        switch returnKey {
        case .done: nextRet = .done
        case .go: nextRet = .go
        case .next: nextRet = .next
        case .search: nextRet = .search
        case .send: nextRet = .send
        case .standard: nextRet = .default
        }
        let changed = keyboardType != nextKb || isSecureTextEntry != nextSecure || returnKeyType != nextRet
        keyboardType = nextKb
        isSecureTextEntry = nextSecure
        returnKeyType = nextRet
        if changed && isFirstResponder {
            reloadInputViews()
        }
    }

    func syncFirstResponder(nativeControlFocused: Bool) {
        if nativeControlFocused {
            if isFirstResponder { _ = resignFirstResponder() }
            return
        }
        guard let handle = appHandle else { return }
        if ironside_app_soft_keyboard_visible(handle) == 1 {
            keyboardAppearance = traitCollection.userInterfaceStyle == .dark ? .dark : .light
            if !isFirstResponder {
                _ = becomeFirstResponder()
            }
        } else if isFirstResponder {
            _ = resignFirstResponder()
        }
    }

    override var canBecomeFirstResponder: Bool {
        guard let handle = appHandle else { return false }
        return ironside_app_soft_keyboard_visible(handle) == 1
    }

    override func traitCollectionDidChange(_ previousTraitCollection: UITraitCollection?) {
        super.traitCollectionDidChange(previousTraitCollection)
        guard traitCollection.hasDifferentColorAppearance(comparedTo: previousTraitCollection) else {
            return
        }
        keyboardAppearance = traitCollection.userInterfaceStyle == .dark ? .dark : .light
        if isFirstResponder {
            reloadInputViews()
        }
    }

    @objc private func handleLongPress(_ recognizer: UILongPressGestureRecognizer) {
        guard recognizer.state == .began,
              let handle = appHandle,
              ironside_app_soft_keyboard_visible(handle) == 1
        else { return }
        UISelectionFeedbackGenerator().selectionChanged()
        if #available(iOS 16.0, *), let menu = editMenuStorage as? UIEditMenuInteraction,
           let hostView = superview {
            let pt = recognizer.location(in: hostView)
            menu.presentEditMenu(with: UIEditMenuConfiguration(identifier: nil, sourcePoint: pt))
        }
    }

    // MARK: - UITextInput Core

    private func queryContext(before: Int = 256, after: Int = 256) -> ImeTextContextDto? {
        guard let handle = appHandle else { return nil }
        return IronsideControlPlane.imeTextContext(handle, maxBeforeChars: before, maxAfterChars: after)
    }

    private func fullText() -> String {
        guard let ctx = queryContext() else { return markedTextBuffer }
        return ctx.textBefore + ctx.textAfter
    }

    var hasText: Bool {
        if let ctx = queryContext(before: 1, after: 1) {
            return !ctx.textBefore.isEmpty || !ctx.textAfter.isEmpty
                || !(ctx.composingText?.isEmpty ?? true)
        }
        return !markedTextBuffer.isEmpty
    }

    func insertText(_ text: String) {
        guard let handle = appHandle, !text.isEmpty else { return }
        inputDelegate?.textWillChange(self)
        if !markedTextBuffer.isEmpty {
            markedTextBuffer = ""
            _ = IronsideControlPlane.onImePreedit(handle, text: "", cursorStart: 0, cursorEnd: 0)
        }
        if text == "\n" || text == "\r" {
            _ = IronsideControlPlane.submit(handle)
        } else {
            _ = IronsideControlPlane.textInput(handle, text: text)
        }
        inputDelegate?.textDidChange(self)
        onDidMutate?()
    }

    func deleteBackward() {
        guard let handle = appHandle else { return }
        inputDelegate?.textWillChange(self)
        if !markedTextBuffer.isEmpty {
            markedTextBuffer.removeLast()
            _ = IronsideControlPlane.onImePreedit(handle, text: markedTextBuffer, cursorStart: Int32(markedTextBuffer.utf8.count), cursorEnd: Int32(markedTextBuffer.utf8.count))
        } else {
            _ = IronsideControlPlane.backspace(handle)
        }
        inputDelegate?.textDidChange(self)
        onDidMutate?()
    }

    var markedTextRange: UITextRange? {
        guard !markedTextBuffer.isEmpty else { return nil }
        let start = selectedOffsetRange.location
        return IronsideTextRange(startOffset: start, endOffset: start + markedTextBuffer.utf16.count)
    }

    var selectedTextRange: UITextRange? {
        get {
            if let ctx = queryContext() {
                let s = max(0, ctx.selectionUtf16Start - ctx.windowStartUtf16)
                let e = max(s, ctx.selectionUtf16End - ctx.windowStartUtf16)
                return IronsideTextRange(startOffset: s, endOffset: e)
            }
            return IronsideTextRange(
                startOffset: selectedOffsetRange.location,
                endOffset: selectedOffsetRange.location + selectedOffsetRange.length
            )
        }
        set {
            guard let r = newValue as? IronsideTextRange else { return }
            selectedOffsetRange = NSRange(location: r.startOffset, length: r.endOffset - r.startOffset)
        }
    }

    func setMarkedText(_ markedText: String?, selectedRange: NSRange) {
        guard let handle = appHandle else { return }
        inputDelegate?.textWillChange(self)
        let text = markedText ?? ""
        markedTextBuffer = text
        let utf16 = text.utf16
        let startUtf16 = max(0, min(selectedRange.location, utf16.count))
        let endUtf16 = max(startUtf16, min(selectedRange.location + selectedRange.length, utf16.count))
        let startIdx = utf16.index(utf16.startIndex, offsetBy: startUtf16)
        let endIdx = utf16.index(utf16.startIndex, offsetBy: endUtf16)
        let cursorStart = Int32(String(text[..<startIdx]).utf8.count)
        let cursorEnd = Int32(String(text[..<endIdx]).utf8.count)
        _ = IronsideControlPlane.onImePreedit(handle, text: text, cursorStart: cursorStart, cursorEnd: cursorEnd)
        inputDelegate?.textDidChange(self)
        onDidMutate?()
    }

    func cancelMarkedTextForBackground() {
        guard let handle = appHandle, !markedTextBuffer.isEmpty else { return }
        markedTextBuffer = ""
        _ = IronsideControlPlane.onImePreedit(handle, text: "", cursorStart: 0, cursorEnd: 0)
    }

    func unmarkText() {
        guard let handle = appHandle, !markedTextBuffer.isEmpty else { return }
        let committed = markedTextBuffer
        markedTextBuffer = ""
        inputDelegate?.textWillChange(self)
        _ = IronsideControlPlane.textInput(handle, text: committed)
        inputDelegate?.textDidChange(self)
        onDidMutate?()
    }

    func text(in range: UITextRange) -> String? {
        guard let r = range as? IronsideTextRange else { return nil }
        let utf16 = Array(fullText().utf16)
        let s = min(r.startOffset, utf16.count)
        let e = min(max(s, r.endOffset), utf16.count)
        return String(utf16CodeUnits: Array(utf16[s..<e]), count: e - s)
    }

    func replace(_ range: UITextRange, withText text: String) { insertText(text) }
    var beginningOfDocument: UITextPosition { IronsideTextPosition(offset: 0) }
    var endOfDocument: UITextPosition { IronsideTextPosition(offset: fullText().utf16.count) }

    func textRange(from fromPosition: UITextPosition, to toPosition: UITextPosition) -> UITextRange? {
        guard let a = fromPosition as? IronsideTextPosition, let b = toPosition as? IronsideTextPosition else { return nil }
        return IronsideTextRange(startOffset: a.offset, endOffset: b.offset)
    }

    func position(from position: UITextPosition, offset: Int) -> UITextPosition? {
        guard let p = position as? IronsideTextPosition else { return nil }
        let next = p.offset + offset
        guard next >= 0 && next <= fullText().utf16.count else { return nil }
        return IronsideTextPosition(offset: next)
    }

    func position(from position: UITextPosition, in direction: UITextLayoutDirection, offset: Int) -> UITextPosition? {
        let delta = (direction == .left || direction == .up) ? -offset : offset
        return self.position(from: position, offset: delta)
    }

    func compare(_ position: UITextPosition, to other: UITextPosition) -> ComparisonResult {
        guard let a = position as? IronsideTextPosition, let b = other as? IronsideTextPosition else { return .orderedSame }
        if a.offset < b.offset { return .orderedAscending }
        if a.offset > b.offset { return .orderedDescending }
        return .orderedSame
    }

    func offset(from: UITextPosition, to toPosition: UITextPosition) -> Int {
        guard let a = from as? IronsideTextPosition, let b = toPosition as? IronsideTextPosition else { return 0 }
        return b.offset - a.offset
    }

    func position(within range: UITextRange, farthestIn direction: UITextLayoutDirection) -> UITextPosition? {
        (direction == .left || direction == .up) ? range.start : range.end
    }

    func characterRange(byExtending position: UITextPosition, in direction: UITextLayoutDirection) -> UITextRange? {
        textRange(from: position, to: position)
    }

    func baseWritingDirection(for position: UITextPosition, in direction: UITextStorageDirection) -> NSWritingDirection { .natural }
    func setBaseWritingDirection(_ writingDirection: NSWritingDirection, for range: UITextRange) {}

    func firstRect(for range: UITextRange) -> CGRect { caretRect(for: range.start) }

    func caretRect(for position: UITextPosition) -> CGRect {
        guard let handle = appHandle, let rect = IronsideControlPlane.imeCaretRect(handle)
        else { return CGRect(x: 16, y: 120, width: 2, height: 22) }
        return CGRect(x: CGFloat(rect.x), y: CGFloat(rect.y), width: max(2, CGFloat(rect.width)), height: max(18, CGFloat(rect.height)))
    }

    func selectionRects(for range: UITextRange) -> [UITextSelectionRect] {
        guard let ctx = queryContext(), !ctx.selectionRects.isEmpty else { return [] }
        return ctx.selectionRects.enumerated().map { idx, r in
            IronsideTextSelectionRect(
                rect: CGRect(x: CGFloat(r.x), y: CGFloat(r.y), width: CGFloat(r.width), height: CGFloat(r.height)),
                containsStart: idx == 0,
                containsEnd: idx == ctx.selectionRects.count - 1
            )
        }
    }

    func closestPosition(to point: CGPoint) -> UITextPosition? { endOfDocument }
    func closestPosition(to point: CGPoint, within range: UITextRange) -> UITextPosition? { range.end }
    func characterRange(at point: CGPoint) -> UITextRange? { nil }

    override func copy(_ sender: Any?) {
        if let text = queryContext()?.selectedText, !text.isEmpty {
            UIPasteboard.general.string = text
        }
    }

    override func cut(_ sender: Any?) {
        guard let text = queryContext()?.selectedText, !text.isEmpty else { return }
        UIPasteboard.general.string = text
        deleteBackward()
    }

    override func paste(_ sender: Any?) {
        if let pasted = UIPasteboard.general.string, !pasted.isEmpty {
            insertText(pasted)
        }
    }

    override func selectAll(_ sender: Any?) {
        let len = fullText().utf16.count
        selectedTextRange = IronsideTextRange(startOffset: 0, endOffset: len)
        onDidMutate?()
    }
}
