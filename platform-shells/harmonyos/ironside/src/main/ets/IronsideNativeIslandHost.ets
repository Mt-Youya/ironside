// IronsideNativeIslandHost.ets
// Dual-mode HarmonyOS Native View Island coordinator for ArkUI Stack + NodeContainer
// alongside XComponent / OH_NativeBuffer external texture hooks (ADR-0011 / ADR-0035 §3).

export type IslandCompositionMode = 'overlay_host' | 'texture_backed';

export interface HarmonyIslandEntry {
  id: number;
  factoryKind: string;
  mode: IslandCompositionMode;
  x: number;
  y: number;
  width: number;
  height: number;
  cornerRadius: number;
  visible: boolean;
  occluded: boolean;
  externalTextureId?: number;
}

export class IronsideNativeIslandHost {
  private entries: Map<number, HarmonyIslandEntry> = new Map();
  private registeredFactories: Set<string> = new Set();
  private focusedId: number | null = null;

  registerFactory(kind: string): boolean {
    const normalized = kind.trim().toLowerCase();
    if (
      normalized.length === 0 ||
      normalized.includes('webview') ||
      normalized.includes('web_view')
    ) {
      return false;
    }
    this.registeredFactories.add(kind);
    return true;
  }

  mount(entry: HarmonyIslandEntry): boolean {
    if (!this.registeredFactories.has(entry.factoryKind)) {
      return false;
    }
    const visible = entry.mode === 'overlay_host' && entry.visible && !entry.occluded;
    this.entries.set(entry.id, { ...entry, visible });
    return true;
  }

  updateGeometry(
    id: number,
    x: number,
    y: number,
    width: number,
    height: number,
    cornerRadius: number
  ): void {
    const existing = this.entries.get(id);
    if (!existing) {
      return;
    }
    this.entries.set(id, { ...existing, x, y, width, height, cornerRadius });
  }

  attachExternalTexture(id: number, textureHandleId: number): void {
    const existing = this.entries.get(id);
    if (!existing) {
      return;
    }
    this.entries.set(id, { ...existing, externalTextureId: textureHandleId });
  }

  setOccluded(id: number, occluded: boolean): void {
    const existing = this.entries.get(id);
    if (!existing) {
      return;
    }
    if (occluded && this.focusedId === id) {
      this.focusedId = null;
    }
    const visible = existing.mode === 'overlay_host' && !occluded;
    this.entries.set(id, { ...existing, occluded, visible });
  }

  focus(id: number): boolean {
    const existing = this.entries.get(id);
    if (!existing || !existing.visible) {
      return false;
    }
    this.focusedId = id;
    return true;
  }

  onGpuSurfaceTouch(): number | null {
    const prev = this.focusedId;
    this.focusedId = null;
    return prev;
  }

  suspendBackground(): void {
    this.focusedId = null;
    this.entries.forEach((entry, id) => {
      this.entries.set(id, { ...entry, visible: false });
    });
  }

  unmount(id: number): void {
    if (this.focusedId === id) {
      this.focusedId = null;
    }
    this.entries.delete(id);
  }

  unmountAll(): void {
    this.focusedId = null;
    this.entries.clear();
  }

  snapshot(): HarmonyIslandEntry[] {
    return Array.from(this.entries.values());
  }
}
