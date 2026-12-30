// Accessibility snapshot/action relay between the N-API bridge and IronsideAccessibilityBridge.

import ironsideNative from 'libironside_napi.so';
import {
  A11yTreeUpdatePayload,
  IronsideAccessibilityBridge,
} from './IronsideAccessibilityBridge';
import {
  IronsideA11yActionRequest,
  IronsideA11yNode,
  IronsideA11ySnapshot,
} from './IronsideHostContracts';

export interface IronsideHostA11yPresentation {
  summary: string;
  focusedLabel: string;
}

export class IronsideHostAccessibilityRelay {
  private bridge: IronsideAccessibilityBridge = new IronsideAccessibilityBridge();
  private lastRevision: number = -1;

  exportSnapshotJson(): string | null {
    return ironsideNative.exportA11ySnapshotJson();
  }

  dispatchActionJson(actionJson: string): number {
    return ironsideNative.dispatchA11yActionJson(actionJson);
  }

  dispatchAction(request: IronsideA11yActionRequest): number {
    return this.dispatchActionJson(JSON.stringify(request));
  }

  sync(): IronsideHostA11yPresentation | null {
    if (this.bridge.isScreenReaderActive()) {
      const patchRaw = ironsideNative.exportA11yUpdateJson();
      if (patchRaw) {
        try {
          const patch = JSON.parse(patchRaw) as A11yTreeUpdatePayload;
          this.bridge.applyUpdate(patch);
          return {
            summary: this.bridge.summaryText(),
            focusedLabel: this.bridge.focusedDescription(patch.focus_id),
          };
        } catch {
          // Fall through to full snapshot.
        }
      }
    }
    const rawJson = this.exportSnapshotJson();
    if (!rawJson) {
      return null;
    }
    try {
      const snapshot = JSON.parse(rawJson) as IronsideA11ySnapshot;
      if (snapshot.revision === this.lastRevision) {
        return null;
      }
      this.lastRevision = snapshot.revision;
      const focused = snapshot.focus_id !== undefined
        ? snapshot.nodes.find((node: IronsideA11yNode) => node.id === snapshot.focus_id)
        : undefined;
      const focusedLabel = focused?.label ?? focused?.description ?? '';
      const labels: string[] = [];
      for (const node of snapshot.nodes) {
        if (node.label && node.label.length > 0) {
          labels.push(node.label);
        }
      }
      const summary = labels.length > 0 ? labels.join(', ') : 'Ironside Surface';
      return { summary, focusedLabel };
    } catch {
      return null;
    }
  }
}
