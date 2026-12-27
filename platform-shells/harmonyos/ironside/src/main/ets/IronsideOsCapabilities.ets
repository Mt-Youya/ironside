// IronsideOsCapabilities.ets
// Single-source declarative 8-domain OS capabilities adapter for HarmonyOS NEXT (ADR-0035 / Ticket 09).
// Calls strictly into generated `IronsideControlPlane` bindings — zero new hand-written N-API glue.

import { IronsideControlPlane } from './generated/IronsideControlPlane';

export type IronsideOsErrorCode =
  | 'denied'
  | 'restricted'
  | 'permanently_denied'
  | 'cancelled'
  | 'unavailable'
  | 'unsupported'
  | 'invalid_input'
  | 'internal';

export interface IronsideOsCapabilityOutcome {
  rc: number;
  rawJson: string | null;
}

export class IronsideOsCapabilitiesBridge {
  dispatchGovernedAction(
    action: string,
    params: Record<string, Object>,
    actor: 'human' | 'agent' = 'human'
  ): IronsideOsCapabilityOutcome {
    const requestJson = JSON.stringify({
      action,
      actor,
      params,
    });
    const rc = IronsideControlPlane.dispatchOsCapabilityJson(requestJson);
    const rawJson = IronsideControlPlane.takeOsCapabilityResultJson();
    return { rc, rawJson };
  }

  /**
   * Maps HarmonyOS `abilityAccessCtrl` / HUKS / UserAuthenticationKit error codes into canonical
   * cross-platform error tokens so permission denials or restricted lists never crash the shell.
   */
  static normalizeOhosError(code: number): IronsideOsErrorCode {
    switch (code) {
      case 201:
      case 12100001:
        return 'denied';
      case 202:
      case 12100006:
        return 'restricted';
      case 12500003:
        return 'cancelled';
      case 12500005:
      case 12500010:
        return 'unavailable';
      case 801:
        return 'unsupported';
      case 401:
        return 'invalid_input';
      default:
        return 'internal';
    }
  }
}
