import Foundation
import UIKit
#if canImport(CIronsideBridge)
import CIronsideBridge
#endif

// MARK: - Accessibility Snapshot & Action DTOs (matching ironside_core::a11y)

struct A11yRectDto: Codable {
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

struct A11yStateDto: Codable {
    let selected: Bool?
    let pressed: Bool?
    let checked: Bool?
    let disabled: Bool?
    let expanded: Bool?
    let focused: Bool?
    let modal: Bool?
    let readonly: Bool?
    let busy: Bool?
    let liveRegion: String?
    let headingLevel: UInt8?

    enum CodingKeys: String, CodingKey {
        case selected
        case pressed
        case checked
        case disabled
        case expanded
        case focused
        case modal
        case readonly
        case busy
        case liveRegion = "live_region"
        case headingLevel = "heading_level"
    }
}

struct A11yNodeDto: Codable {
    let id: UInt64
    let semanticKey: String?
    let role: String
    let label: String?
    let value: String?
    let description: String?
    let state: A11yStateDto
    let children: [UInt64]?
    let bounds: A11yRectDto
    let supportedActions: [String]?

    enum CodingKeys: String, CodingKey {
        case id
        case semanticKey = "semantic_key"
        case role
        case label
        case value
        case description
        case state
        case children
        case bounds
        case supportedActions = "supported_actions"
    }
}

struct A11ySnapshotDto: Codable {
    let revision: UInt64
    let scaleFactor: Float
    let rootId: UInt64?
    let focusId: UInt64?
    let nodes: [A11yNodeDto]

    enum CodingKeys: String, CodingKey {
        case revision
        case scaleFactor = "scale_factor"
        case rootId = "root_id"
        case focusId = "focus_id"
        case nodes
    }
}

enum A11yActionPayloadDto: Encodable {
    case text(String)
    case numeric(Double)

    enum CodingKeys: String, CodingKey {
        case kind
        case value
    }

    func encode(to encoder: Encoder) throws {
        var container = encoder.container(keyedBy: CodingKeys.self)
        switch self {
        case .text(let value):
            try container.encode("text", forKey: .kind)
            try container.encode(value, forKey: .value)
        case .numeric(let value):
            try container.encode("numeric", forKey: .kind)
            try container.encode(value, forKey: .value)
        }
    }
}

struct A11yActionRequestDto: Encodable {
    let targetId: UInt64?
    let targetKey: String?
    let action: String
    let payload: A11yActionPayloadDto?

    enum CodingKeys: String, CodingKey {
        case targetId = "target_id"
        case targetKey = "target_key"
        case action
        case payload
    }
}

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
            if (node.supportedActions ?? []).contains("click") {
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
    private let decoder = JSONDecoder()
    private let encoder = JSONEncoder()

    var onDidDispatchAction: (() -> Void)?

    init(hostView: UIView) {
        self.hostView = hostView
        hostView.isAccessibilityElement = false
    }

    func attach(handle: OpaquePointer?) {
        self.appHandle = handle
        self.lastRevision = nil
    }

    func refresh(handle: OpaquePointer?) {
        self.appHandle = handle
        guard let handle, let hostView else { return }
        guard let rawJson = ironside_app_export_a11y_snapshot_json(handle) else { return }
        defer { ironside_string_free(rawJson) }

        let jsonStr = String(cString: rawJson)
        guard let data = jsonStr.data(using: .utf8),
              let snapshot = try? decoder.decode(A11ySnapshotDto.self, from: data)
        else { return }

        let orderedNodes = collectAccessibleNodes(from: snapshot)
        let elements = orderedNodes.map { node in
            IronsideAccessibilityElement(accessibilityContainer: hostView, node: node, bridge: self)
        }
        hostView.accessibilityElements = elements

        if lastRevision != snapshot.revision {
            lastRevision = snapshot.revision
            let focusedElement = snapshot.focusId.flatMap { focusId in
                elements.first(where: { $0.node.id == focusId })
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

    private func collectAccessibleNodes(from snapshot: A11ySnapshotDto) -> [A11yNodeDto] {
        var byId: [UInt64: A11yNodeDto] = [:]
        byId.reserveCapacity(snapshot.nodes.count)
        for node in snapshot.nodes {
            byId[node.id] = node
        }

        var ordered: [A11yNodeDto] = []
        var visited = Set<UInt64>()

        func visit(_ id: UInt64) {
            guard visited.insert(id).inserted, let node = byId[id] else { return }
            if shouldExposeElement(node) {
                ordered.append(node)
            }
            for childId in node.children ?? [] {
                visit(childId)
            }
        }

        if let rootId = snapshot.rootId {
            visit(rootId)
        }
        for node in snapshot.nodes where !visited.contains(node.id) {
            if shouldExposeElement(node) {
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
        let hasActions = !(node.supportedActions?.isEmpty ?? true)
        let hasChildren = !(node.children?.isEmpty ?? true)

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
