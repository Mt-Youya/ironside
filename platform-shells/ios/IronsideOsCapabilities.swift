// IronsideOsCapabilities.swift
// Single-source declarative 8-domain OS capabilities adapter for iOS (ADR-0035 / Ticket 09).
// Routes all requests strictly through generated `IronsideControlPlane` bindings — zero new
// hand-written C-FFI control-plane symbols.

#if canImport(UIKit)
import Foundation
import LocalAuthentication
import Security
import UIKit

public enum IronsideOsErrorCode: String, Codable {
    case denied
    case restricted
    case permanentlyDenied = "permanently_denied"
    case cancelled
    case unavailable
    case unsupported
    case invalidInput = "invalid_input"
    case internalError = "internal"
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

public final class IronsideOsCapabilitiesBridge {
    private let encoder = JSONEncoder()
    private let decoder = JSONDecoder()

    public init() {}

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

    /// Samples current iOS device power & thermal state without spawning subprocesses.
    public static func sampleDeviceState() -> [String: Any] {
        let device = UIDevice.current
        device.isBatteryMonitoringEnabled = true
        let thermal: String = switch ProcessInfo.processInfo.thermalState {
        case .nominal: "nominal"
        case .fair: "fair"
        case .serious: "serious"
        case .critical: "critical"
        @unknown default: "unknown"
        }
        return [
            "battery_level": device.batteryLevel >= 0 ? device.batteryLevel : -1.0,
            "low_power_mode": ProcessInfo.processInfo.isLowPowerModeEnabled,
            "thermal_state": thermal,
        ]
    }
}
#endif
