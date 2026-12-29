import Foundation
import UIKit
#if canImport(CIronsideBridge)
import CIronsideBridge
#endif

// All Layer B A11y DTO types (`A11yRectDto`, `A11yStateDto`, `A11yNodeDto`, `A11ySnapshotDto`,
// `A11yActionPayloadDto`, `A11yActionRequestDto`, including `A11yRectDto.cgRect`) are generated
// from the single Rust source of truth in `Generated/IronsideControlPlane.swift` via
// `cargo run -p ironside-xtask -- bindgen`.

// MARK: - Live UIAccessibilityElement Wrapper

final class IronsideAccessibilityElement: UIAccessibilityElement {
    let node: A11yNodeDto
    private weak var hostView: UIView?
    private weak var bridge: IronsideAccessibilityBridge?

    init(
        accessibilityContainer container: UIView,
        node: A11yNodeDto,
        bridge: IronsideAccessibilityBridge
    ) {
        self.node = node
        self.hostView = container
        self.bridge = bridge
        super.init(accessibilityContainer: container)

        self.isAccessibilityElement = true
        self.accessibilityIdentifier = node.semanticKey ?? String(node.id)
        self.accessibilityLabel = node.label ?? node.description
        if let value = node.value {
            self.accessibilityValue = value
        } else if let checked = node.state.checked {
            self.accessibilityValue = checked ? "1" : "0"
        }
        if node.label != nil, let desc = node.description, desc != node.label {
            self.accessibilityHint = desc
        }
        self.accessibilityTraits = Self.mapTraits(for: node)
        self.accessibilityViewIsModal = node.state.modal ?? false
    }

    override var accessibilityFrame: CGRect {
        get {
            guard let hostView else { return node.bounds.cgRect }
            return UIAccessibility.convertToScreenCoordinates(node.bounds.cgRect, in: hostView)
        }
        set {
            super.accessibilityFrame = newValue
        }
    }

    override func accessibilityActivate() -> Bool {
        guard let bridge else { return false }
        return bridge.dispatchAction(for: node, action: "click", payload: nil)
    }

    override func accessibilityElementDidBecomeFocused() {
        super.accessibilityElementDidBecomeFocused()
        _ = bridge?.dispatchAction(for: node, action: "focus", payload: nil)
    }

    override func accessibilityElementDidLoseFocus() {
        super.accessibilityElementDidLoseFocus()
        _ = bridge?.dispatchAction(for: node, action: "blur", payload: nil)
    }

    override func accessibilityIncrement() {
        _ = bridge?.dispatchAction(for: node, action: "increment", payload: nil)
    }

    override func accessibilityDecrement() {
        _ = bridge?.dispatchAction(for: node, action: "decrement", payload: nil)
    }

    private static func mapTraits(for node: A11yNodeDto) -> UIAccessibilityTraits {
        var traits: UIAccessibilityTraits = []
        switch node.role.lowercased() {
        case "button", "menu_item", "disclosure", "tab", "radio":
            traits.insert(.button)
        case "check_box", "checkbox", "switch":
            traits.insert(.button)
            if node.state.checked == true {
                traits.insert(.selected)
            }
        case "link":
            traits.insert(.link)
        case "heading":
            traits.insert(.header)
        case "text_input", "text_field", "combobox":
            traits.insert(.allowsDirectInteraction)
        case "image", "graphics_object", "canvas":
            traits.insert(.image)
        case "text", "label", "paragraph", "code", "blockquote":
            traits.insert(.staticText)
        case "slider", "spin_button":
            traits.insert(.adjustable)
        case "progress_bar", "meter", "status", "spinner":
            traits.insert(.updatesFrequently)
        case "dialog", "alert_dialog", "alert":
            traits.insert(.summaryElement)
        default:
            if node.supportedActions.contains("click") {
                traits.insert(.button)
            }
        }

        if node.state.selected == true {
            traits.insert(.selected)
        }
        if node.state.disabled == true {
            traits.insert(.notEnabled)
        }
        return traits
    }
}

// MARK: - Accessibility Tree Bridge

final class IronsideAccessibilityBridge {
    private weak var hostView: UIView?
    private var appHandle: OpaquePointer?
    private var lastRevision: UInt64?
    private var rootId: UInt64?
    private var focusId: UInt64?
    private var nodesById: [UInt64: A11yNodeDto] = [:]
    private let decoder = JSONDecoder()
    private let encoder = JSONEncoder()

    var onDidDispatchAction: (() -> Void)?

    init(hostView: UIView) {
        self.hostView = hostView
        hostView.isAccessibilityElement = false
        NotificationCenter.default.addObserver(
            self,
            selector: #selector(handleVoiceOverStatusDidChange),
            name: UIAccessibility.voiceOverStatusDidChangeNotification,
            object: nil
        )
    }

    deinit {
        NotificationCenter.default.removeObserver(self)
    }

    @objc private func handleVoiceOverStatusDidChange() {
        refresh(handle: appHandle)
        onDidDispatchAction?()
    }

    func attach(handle: OpaquePointer?) {
        self.appHandle = handle
        self.lastRevision = nil
        self.rootId = nil
        self.focusId = nil
        self.nodesById.removeAll()
        if let handle {
            _ = ironside_app_set_screen_reader_active(handle, UIAccessibility.isVoiceOverRunning ? 1 : 0)
        }
    }

    func refresh(handle: OpaquePointer?) {
        self.appHandle = handle
        guard let handle, let hostView else { return }
        let active = UIAccessibility.isVoiceOverRunning
        _ = ironside_app_set_screen_reader_active(handle, active ? 1 : 0)
        if !active {
            nodesById.removeAll()
            hostView.accessibilityElements = []
            return
        }

        // Prefer minimal incremental A11yTreeUpdateDto patches (ADR-0040 §4); bootstrap from full
        // snapshot only when incremental cache is empty and no delta arrived.
        if let rawPatch = ironside_app_export_a11y_update_json(handle) {
            defer { ironside_string_free(rawPatch) }
            let jsonStr = String(cString: rawPatch)
            if let data = jsonStr.data(using: .utf8),
               let update = try? decoder.decode(A11yTreeUpdateDto.self, from: data)
            {
                applyIncrementalUpdate(update, in: hostView)
                return
            }
        }
        if !nodesById.isEmpty {
            return
        }

        guard let rawJson = ironside_app_export_a11y_snapshot_json(handle) else { return }
        defer { ironside_string_free(rawJson) }

        let jsonStr = String(cString: rawJson)
        guard let data = jsonStr.data(using: .utf8),
              let snapshot = try? decoder.decode(A11ySnapshotDto.self, from: data)
        else { return }

        nodesById.removeAll(keepingCapacity: true)
        for node in snapshot.nodes {
            nodesById[node.id] = node
        }
        rootId = snapshot.rootId
        focusId = snapshot.focusId
        rebuildElements(revision: snapshot.revision, in: hostView)
    }

    private func applyIncrementalUpdate(_ update: A11yTreeUpdateDto, in hostView: UIView) {
        if update.isFullTree {
            nodesById.removeAll(keepingCapacity: true)
        }
        for removed in update.removedNodes {
            nodesById.removeValue(forKey: removed)
        }
        for updated in update.updatedNodes {
            nodesById[updated.id] = updated
        }
        rootId = update.rootId
        focusId = update.focusId
        rebuildElements(revision: update.revision, in: hostView)
        for ann in update.liveAnnouncements where !ann.message.isEmpty {
            UIAccessibility.post(notification: .announcement, argument: ann.message)
        }
    }

    private func rebuildElements(revision: UInt64, in hostView: UIView) {
        let orderedNodes = collectAccessibleNodes(from: nodesById, rootId: rootId)
        let elements = orderedNodes.map { node in
            IronsideAccessibilityElement(accessibilityContainer: hostView, node: node, bridge: self)
        }
        hostView.accessibilityElements = elements

        if lastRevision != revision {
            lastRevision = revision
            let focusedElement = focusId.flatMap { fid in
                elements.first(where: { $0.node.id == fid })
            }
            UIAccessibility.post(notification: .layoutChanged, argument: focusedElement)
        }
    }

    @discardableResult
    func dispatchAction(
        for node: A11yNodeDto,
        action: String,
        payload: A11yActionPayloadDto?
    ) -> Bool {
        guard let handle = appHandle else { return false }
        let request = A11yActionRequestDto(
            targetId: node.semanticKey == nil ? node.id : nil,
            targetKey: node.semanticKey,
            action: action,
            payload: payload
        )
        guard let jsonData = try? encoder.encode(request), !jsonData.isEmpty else {
            return false
        }
        let rc: Int32 = jsonData.withUnsafeBytes { rawBuf in
            guard let ptr = rawBuf.bindMemory(to: UInt8.self).baseAddress else { return -1 }
            return ironside_app_dispatch_a11y_action_json(handle, ptr, rawBuf.count)
        }
        if rc == 0 {
            onDidDispatchAction?()
            return true
        }
        return false
    }

    private func collectAccessibleNodes(
        from byId: [UInt64: A11yNodeDto],
        rootId: UInt64?
    ) -> [A11yNodeDto] {
        var ordered: [A11yNodeDto] = []
        var visited = Set<UInt64>()

        func visit(_ id: UInt64) {
            guard visited.insert(id).inserted, let node = byId[id] else { return }
            if shouldExposeElement(node) {
                ordered.append(node)
            }
            for childId in node.children {
                visit(childId)
            }
        }

        if let rootId {
            visit(rootId)
        }
        for id in byId.keys.sorted() where !visited.contains(id) {
            if let node = byId[id], shouldExposeElement(node) {
                ordered.append(node)
            }
        }
        return ordered
    }

    private func shouldExposeElement(_ node: A11yNodeDto) -> Bool {
        let role = node.role.lowercased()
        if role == "none" {
            return false
        }
        let hasContent = !(node.label?.isEmpty ?? true)
            || !(node.value?.isEmpty ?? true)
            || !(node.description?.isEmpty ?? true)
        let hasActions = !node.supportedActions.isEmpty
        let hasChildren = !node.children.isEmpty

        let containerRoles: Set<String> = [
            "window", "region", "group", "list", "form", "main", "navigation",
            "banner", "content_info", "complementary", "article", "table",
            "grid", "row", "tab_list", "menu", "radio_group", "tree",
        ]
        if containerRoles.contains(role) && hasChildren && !hasActions && !hasContent {
            return false
        }
        return hasContent || hasActions || !hasChildren
    }
}
