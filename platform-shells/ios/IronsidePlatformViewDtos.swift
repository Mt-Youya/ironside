import Foundation
import UIKit

struct NativeColorDto: Decodable {
    let r: UInt8
    let g: UInt8
    let b: UInt8
    let a: UInt8

    var uiColor: UIColor {
        UIColor(
            red: CGFloat(r) / 255.0,
            green: CGFloat(g) / 255.0,
            blue: CGFloat(b) / 255.0,
            alpha: CGFloat(a) / 255.0
        )
    }
}

struct NativeSelectOptionDto: Decodable, Equatable {
    let value: String
    let label: String
}

struct NativeControlKindDto: Decodable {
    let kind: String
    let value: String?
    let placeholder: String?
    let keyboard: String?
    let returnKey: String?
    let disabled: Bool?
    let numValue: Double?
    let min: Double?
    let max: Double?
    let step: Double?
    let precision: UInt8?
    let year: Int32?
    let month: UInt8?
    let day: UInt8?
    let mode: String?
    let options: [NativeSelectOptionDto]?
    let selectedValue: String?
    let checked: Bool?
    let label: String?

    enum CodingKeys: String, CodingKey {
        case kind, value, placeholder, keyboard, disabled, min, max, step, precision
        case year, month, day, mode, options, checked, label
        case returnKey = "return_key"
        case selectedValue = "selected_value"
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        kind = try c.decode(String.self, forKey: .kind)
        if kind == "number_input" {
            numValue = try c.decodeIfPresent(Double.self, forKey: .value)
            value = nil
        } else {
            value = try c.decodeIfPresent(String.self, forKey: .value)
            numValue = nil
        }
        placeholder = try c.decodeIfPresent(String.self, forKey: .placeholder)
        keyboard = try c.decodeIfPresent(String.self, forKey: .keyboard)
        returnKey = try c.decodeIfPresent(String.self, forKey: .returnKey)
        disabled = try c.decodeIfPresent(Bool.self, forKey: .disabled)
        min = try c.decodeIfPresent(Double.self, forKey: .min)
        max = try c.decodeIfPresent(Double.self, forKey: .max)
        step = try c.decodeIfPresent(Double.self, forKey: .step)
        precision = try c.decodeIfPresent(UInt8.self, forKey: .precision)
        year = try c.decodeIfPresent(Int32.self, forKey: .year)
        month = try c.decodeIfPresent(UInt8.self, forKey: .month)
        day = try c.decodeIfPresent(UInt8.self, forKey: .day)
        mode = try c.decodeIfPresent(String.self, forKey: .mode)
        options = try c.decodeIfPresent([NativeSelectOptionDto].self, forKey: .options)
        selectedValue = try c.decodeIfPresent(String.self, forKey: .selectedValue)
        checked = try c.decodeIfPresent(Bool.self, forKey: .checked)
        label = try c.decodeIfPresent(String.self, forKey: .label)
    }
}

struct NativeControlDescriptorDto: Decodable {
    let kind: NativeControlKindDto
    let cornerRadius: Float
    let accentColor: NativeColorDto?
    let isDark: Bool
    let syncRevision: UInt64

    enum CodingKeys: String, CodingKey {
        case kind
        case cornerRadius = "corner_radius"
        case accentColor = "accent_color"
        case isDark = "is_dark"
        case syncRevision = "sync_revision"
    }
}

struct NativeControlSnapshotDto: Decodable {
    let id: UInt64
    let x: Float
    let y: Float
    let width: Float
    let height: Float
    let clipX: Float?
    let clipY: Float?
    let clipWidth: Float?
    let clipHeight: Float?
    let visible: Bool
    let descriptor: NativeControlDescriptorDto

    enum CodingKeys: String, CodingKey {
        case id, x, y, width, height, visible, descriptor
        case clipX = "clip_x"
        case clipY = "clip_y"
        case clipWidth = "clip_width"
        case clipHeight = "clip_height"
    }
}
