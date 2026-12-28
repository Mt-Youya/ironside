import Foundation
import UIKit
#if canImport(CIronsideBridge)
import CIronsideBridge
#endif

private final class HostedControlEntry {
    let kindTag: String
    let view: UIView
    var lastEmittedRevision: UInt64 = 0
    var minVal: Double = 0
    var maxVal: Double = 100
    var stepVal: Double = 1
    var precision: UInt8 = 0

    init(kindTag: String, view: UIView) {
        self.kindTag = kindTag
        self.view = view
    }
}

/// Manages real UIKit native views for `.native()` widgets (Native View Island, ADR-0041):
/// `UITextField`, numeric `UITextField`, `UITextView`, `UIDatePicker`, `UIButton+UIMenu`, and
/// `UISwitch`, with layout/clip/theme sync, `sync_revision` echo suppression, and overlay hiding.
final class IronsidePlatformViewHost: NSObject, UITextFieldDelegate, UITextViewDelegate {
    private weak var hostView: UIView?
    private var appHandle: OpaquePointer?
    private let onDidDispatchEvent: () -> Void
    private let onNativeFocusChanged: (Bool) -> Void

    private var entries: [UInt64: HostedControlEntry] = [:]
    private var viewToId: [ObjectIdentifier: UInt64] = [:]
    private var focusedControlId: UInt64?
    private let decoder = JSONDecoder()
    var hasFocusedNativeControl: Bool { focusedControlId != nil }
    var hasVisibleControls: Bool { entries.values.contains { !$0.view.isHidden } }

    init(hostView: UIView, onDidDispatchEvent: @escaping () -> Void, onNativeFocusChanged: @escaping (Bool) -> Void) {
        self.hostView = hostView; self.onDidDispatchEvent = onDidDispatchEvent; self.onNativeFocusChanged = onNativeFocusChanged
        super.init()
    }
    func attach(handle: OpaquePointer?) { appHandle = handle }
    func resignAllResponders() {
        guard let focusedId = focusedControlId, let entry = entries[focusedId] else { return }
        if entry.view.isFirstResponder { entry.view.resignFirstResponder() }
        focusedControlId = nil; onNativeFocusChanged(false)
    }
    func destroyAll() { for id in Array(entries.keys) { removeControl(id: id) }; focusedControlId = nil }

    func syncFromEngine() {
        guard let handle = appHandle,
              let json = IronsideControlPlane.exportNativeControlsJson(handle),
              let data = json.data(using: .utf8),
              let snapshots = try? decoder.decode([NativeControlSnapshotDto].self, from: data)
        else { return }

        var liveIds = Set<UInt64>()
        for snap in snapshots {
            liveIds.insert(snap.id)
            reconcile(snapshot: snap)
        }
        for existingId in Array(entries.keys) where !liveIds.contains(existingId) { removeControl(id: existingId) }
    }

    #if DEBUG
    func syncFromRemoteControls(_ remoteControls: [[String: Any]], syncGuard: PreviewNativeControlSyncGuard) {
        guard let data = try? JSONSerialization.data(withJSONObject: remoteControls),
              let snapshots = try? decoder.decode([NativeControlSnapshotDto].self, from: data)
        else { return }
        var liveIds = Set<UInt64>()
        for snap in snapshots {
            liveIds.insert(snap.id)
            if syncGuard.shouldApply(widgetId: snap.id, syncRevision: snap.descriptor.syncRevision) {
                reconcile(snapshot: snap)
            }
        }
        for existingId in Array(entries.keys) where !liveIds.contains(existingId) { removeControl(id: existingId) }
    }
    #endif

    private func reconcile(snapshot: NativeControlSnapshotDto) {
        guard let container = hostView else { return }
        let kindTag = snapshot.descriptor.kind.kind

        if let existing = entries[snapshot.id], existing.kindTag != kindTag {
            removeControl(id: snapshot.id)
        }

        let entry: HostedControlEntry
        if let existing = entries[snapshot.id] {
            entry = existing
        } else {
            let created = makeControl(id: snapshot.id, kind: snapshot.descriptor.kind)
            container.addSubview(created)
            entry = HostedControlEntry(kindTag: kindTag, view: created)
            entries[snapshot.id] = entry
            viewToId[ObjectIdentifier(created)] = snapshot.id
        }

        let rect = CGRect(
            x: CGFloat(snapshot.x),
            y: CGFloat(snapshot.y),
            width: max(1, CGFloat(snapshot.width)),
            height: max(1, CGFloat(snapshot.height))
        )
        if entry.view.frame != rect {
            entry.view.frame = rect
        }

        if !snapshot.visible && entry.view.isFirstResponder { entry.view.resignFirstResponder() }
        entry.view.isHidden = !snapshot.visible
        if let cx = snapshot.clipX, let cy = snapshot.clipY, let cw = snapshot.clipWidth, let ch = snapshot.clipHeight {
            let visibleRect = rect.intersection(CGRect(x: CGFloat(cx), y: CGFloat(cy), width: max(0, CGFloat(cw)), height: max(0, CGFloat(ch))))
            if visibleRect.isNull || visibleRect.width < 1 || visibleRect.height < 1 {
                entry.view.isHidden = true; entry.view.layer.mask = nil
            } else if visibleRect != rect {
                let local = CGRect(x: visibleRect.origin.x - rect.origin.x, y: visibleRect.origin.y - rect.origin.y, width: visibleRect.width, height: visibleRect.height)
                let mask = (entry.view.layer.mask as? CAShapeLayer) ?? CAShapeLayer()
                mask.path = UIBezierPath(rect: local).cgPath
                entry.view.layer.mask = mask
            } else { entry.view.layer.mask = nil }
        } else { entry.view.layer.mask = nil }
        entry.view.overrideUserInterfaceStyle = snapshot.descriptor.isDark ? .dark : .light
        if let accent = snapshot.descriptor.accentColor?.uiColor {
            entry.view.tintColor = accent
        }

        applyDescriptor(entry: entry, id: snapshot.id, descriptor: snapshot.descriptor)
    }

    private func makeControl(id: UInt64, kind: NativeControlKindDto) -> UIView {
        switch kind.kind {
        case "text_input", "number_input":
            let tf = UITextField(frame: .zero)
            tf.borderStyle = .none
            tf.backgroundColor = UIColor.white.withAlphaComponent(0.92)
            tf.layer.cornerRadius = 14
            tf.layer.masksToBounds = true
            tf.font = .systemFont(ofSize: 15, weight: .medium)
            tf.leftView = UIView(frame: CGRect(x: 0, y: 0, width: 12, height: 1))
            tf.leftViewMode = .always
            tf.clearButtonMode = .whileEditing
            tf.delegate = self
            tf.addTarget(self, action: #selector(handleTextFieldChanged(_:)), for: .editingChanged)
            return tf
        case "text_area":
            let tv = UITextView(frame: .zero)
            tv.font = .systemFont(ofSize: 15)
            tv.layer.borderWidth = 1
            tv.layer.borderColor = UIColor.separator.cgColor
            tv.delegate = self
            return tv
        case "date_picker":
            let dp = UIDatePicker(frame: .zero)
            dp.preferredDatePickerStyle = .compact
            dp.backgroundColor = .clear
            dp.contentHorizontalAlignment = .trailing
            dp.addTarget(self, action: #selector(handleDatePickerChanged(_:)), for: .valueChanged)
            return dp
        case "select":
            let btn = UIButton(type: .system)
            btn.configuration = .tinted()
            btn.showsMenuAsPrimaryAction = true
            btn.changesSelectionAsPrimaryAction = true
            return btn
        case "switch":
            let sw = UISwitch(frame: .zero)
            sw.addTarget(self, action: #selector(handleSwitchChanged(_:)), for: .valueChanged)
            return sw
        default:
            return UIView(frame: .zero)
        }
    }

    private func applyDescriptor(
        entry: HostedControlEntry,
        id: UInt64,
        descriptor: NativeControlDescriptorDto
    ) {
        let k = descriptor.kind
        let disabled = k.disabled ?? false
        let skipEcho = entry.view.isFirstResponder && descriptor.syncRevision <= entry.lastEmittedRevision

        if let tf = entry.view as? UITextField {
            tf.isEnabled = !disabled
            tf.layer.cornerRadius = max(12, CGFloat(descriptor.cornerRadius))
            tf.backgroundColor = descriptor.isDark
                ? UIColor(white: 0.16, alpha: 0.94)
                : UIColor.white.withAlphaComponent(0.94)
            tf.textColor = descriptor.isDark ? .white : UIColor(white: 0.08, alpha: 1.0)
            if k.kind == "number_input" {
                entry.minVal = k.min ?? 0
                entry.maxVal = k.max ?? 100
                entry.stepVal = k.step ?? 1
                entry.precision = k.precision ?? 0
                tf.keyboardType = entry.precision > 0 ? .decimalPad : .numberPad
                tf.isSecureTextEntry = false
                if !skipEcho, let num = k.numValue {
                    let formatted = String(format: "%.\(entry.precision)f", num)
                    if tf.text != formatted { tf.text = formatted }
                }
            } else {
                tf.placeholder = k.placeholder ?? ""
                configureTextFieldKeyboard(tf, keyboard: k.keyboard, returnKey: k.returnKey)
                if !skipEcho, let val = k.value, tf.text != val {
                    tf.text = val
                }
            }
        } else if let tv = entry.view as? UITextView {
            tv.isEditable = !disabled
            tv.layer.cornerRadius = CGFloat(descriptor.cornerRadius)
            if !skipEcho, let val = k.value, tv.text != val {
                tv.text = val
            }
        } else if let dp = entry.view as? UIDatePicker {
            dp.isEnabled = !disabled
            dp.datePickerMode = k.mode == "time" ? .time : (k.mode == "date_time" ? .dateAndTime : .date)
            if let y = k.year, let m = k.month, let d = k.day {
                var comps = DateComponents()
                comps.year = Int(y)
                comps.month = Int(m)
                comps.day = Int(d)
                if let date = Calendar.current.date(from: comps), abs(dp.date.timeIntervalSince(date)) > 43_200 {
                    dp.setDate(date, animated: false)
                }
            }
        } else if let btn = entry.view as? UIButton {
            btn.isEnabled = !disabled
            let opts = k.options ?? []
            let selected = k.selectedValue ?? ""
            let actions = opts.map { opt in
                UIAction(
                    title: opt.label,
                    state: opt.value == selected ? .on : .off
                ) { [weak self] _ in
                    self?.emitSelectionChanged(id: id, value: opt.value)
                }
            }
            btn.menu = UIMenu(children: actions)
            let title = opts.first(where: { $0.value == selected })?.label ?? (k.placeholder ?? "Select")
            btn.setTitle(title, for: .normal)
        } else if let sw = entry.view as? UISwitch {
            sw.isEnabled = !disabled
            sw.onTintColor = descriptor.isDark
                ? UIColor(red: 0.97, green: 0.84, blue: 0.39, alpha: 1.0)
                : UIColor(white: 0.08, alpha: 1.0)
            if let on = k.checked, sw.isOn != on {
                sw.setOn(on, animated: true)
            }
        }
    }

    private func configureTextFieldKeyboard(_ tf: UITextField, keyboard: String?, returnKey: String?) {
        switch keyboard {
        case "email": (tf.keyboardType, tf.isSecureTextEntry) = (.emailAddress, false)
        case "url": (tf.keyboardType, tf.isSecureTextEntry) = (.URL, false)
        case "number": (tf.keyboardType, tf.isSecureTextEntry) = (.numberPad, false)
        case "decimal": (tf.keyboardType, tf.isSecureTextEntry) = (.decimalPad, false)
        case "phone": (tf.keyboardType, tf.isSecureTextEntry) = (.phonePad, false)
        case "password": (tf.keyboardType, tf.isSecureTextEntry) = (.default, true)
        default: (tf.keyboardType, tf.isSecureTextEntry) = (.default, false)
        }
        switch returnKey {
        case "done": tf.returnKeyType = .done
        case "go": tf.returnKeyType = .go
        case "next": tf.returnKeyType = .next
        case "search": tf.returnKeyType = .search
        case "send": tf.returnKeyType = .send
        default: tf.returnKeyType = .default
        }
    }

    private func removeControl(id: UInt64) {
        guard let entry = entries.removeValue(forKey: id) else { return }
        viewToId.removeValue(forKey: ObjectIdentifier(entry.view))
        if focusedControlId == id {
            focusedControlId = nil
            onNativeFocusChanged(false)
        }
        entry.view.removeFromSuperview()
    }

    // MARK: - Control Event Bridges

    @objc private func handleTextFieldChanged(_ sender: UITextField) {
        guard let id = viewToId[ObjectIdentifier(sender)], let entry = entries[id] else { return }
        entry.lastEmittedRevision &+= 1
        let text = sender.text ?? ""
        if entry.kindTag == "number_input" {
            if let parsed = Double(text) {
                let clamped = max(entry.minVal, min(entry.maxVal, parsed))
                dispatchEvent(["event": "number_changed", "widget_id": id, "value": clamped, "revision": entry.lastEmittedRevision])
            }
        } else {
            dispatchEvent(["event": "text_changed", "widget_id": id, "value": text, "revision": entry.lastEmittedRevision])
        }
    }

    @objc private func handleDatePickerChanged(_ sender: UIDatePicker) {
        guard let id = viewToId[ObjectIdentifier(sender)], let entry = entries[id] else { return }
        entry.lastEmittedRevision &+= 1
        let comps = Calendar.current.dateComponents([.year, .month, .day], from: sender.date)
        dispatchEvent(["event": "date_changed", "widget_id": id, "year": comps.year ?? 2026, "month": comps.month ?? 1, "day": comps.day ?? 1, "revision": entry.lastEmittedRevision])
    }

    @objc private func handleSwitchChanged(_ sender: UISwitch) {
        guard let id = viewToId[ObjectIdentifier(sender)], let entry = entries[id] else { return }
        entry.lastEmittedRevision &+= 1
        dispatchEvent(["event": "switch_toggled", "widget_id": id, "checked": sender.isOn, "revision": entry.lastEmittedRevision])
    }

    private func emitSelectionChanged(id: UInt64, value: String) {
        guard let entry = entries[id] else { return }
        entry.lastEmittedRevision &+= 1
        dispatchEvent(["event": "selection_changed", "widget_id": id, "value": value, "revision": entry.lastEmittedRevision])
    }

    func textFieldDidBeginEditing(_ textField: UITextField) { notifyFocus(view: textField, focused: true) }
    func textFieldDidEndEditing(_ textField: UITextField) { notifyFocus(view: textField, focused: false) }
    func textFieldShouldReturn(_ textField: UITextField) -> Bool {
        if let id = viewToId[ObjectIdentifier(textField)] {
            dispatchEvent(["event": "submitted", "widget_id": id, "value": textField.text ?? ""])
        }
        textField.resignFirstResponder()
        return true
    }

    func textViewDidBeginEditing(_ textView: UITextView) { notifyFocus(view: textView, focused: true) }
    func textViewDidEndEditing(_ textView: UITextView) { notifyFocus(view: textView, focused: false) }
    func textViewDidChange(_ textView: UITextView) {
        guard let id = viewToId[ObjectIdentifier(textView)], let entry = entries[id] else { return }
        entry.lastEmittedRevision &+= 1
        dispatchEvent(["event": "text_changed", "widget_id": id, "value": textView.text ?? "", "revision": entry.lastEmittedRevision])
    }

    private func notifyFocus(view: UIView, focused: Bool) {
        guard let id = viewToId[ObjectIdentifier(view)] else { return }
        if focused {
            focusedControlId = id
            onNativeFocusChanged(true)
            dispatchEvent(["event": "focused", "widget_id": id])
        } else {
            if focusedControlId == id { focusedControlId = nil; onNativeFocusChanged(false) }
            dispatchEvent(["event": "blurred", "widget_id": id])
        }
    }

    private func dispatchEvent(_ payload: [String: Any]) {
        guard let handle = appHandle,
              let data = try? JSONSerialization.data(withJSONObject: payload),
              let json = String(data: data, encoding: .utf8)
        else { return }
        _ = IronsideControlPlane.dispatchNativeControlEventJson(handle, eventJson: json)
        onDidDispatchEvent()
    }
}
