import { inputMethod } from '@kit.IMEKit';
import ironsideNative from 'libironside_napi.so';

interface IronsideA11yNode {
  id: number;
  semantic_key?: string;
  role: string;
  label?: string;
  value?: string;
  description?: string;
}

interface IronsideA11ySnapshot {
  revision: number;
  scale_factor: number;
  root_id?: number;
  focus_id?: number;
  nodes: IronsideA11yNode[];
}

interface IronsideA11yActionPayload {
  kind: 'text' | 'numeric';
  value: string | number;
}

interface IronsideA11yActionRequest {
  target_id?: number;
  target_key?: string;
  action: string;
  payload?: IronsideA11yActionPayload;
}

@Entry
@Component
struct IronsidePage {
  private xComponentController: XComponentController = new XComponentController();
  private imeController: inputMethod.InputMethodController = inputMethod.getController();
  private imeAttached: boolean = false;
  private alive: boolean = false;
  private clockStartMs: number = 0;
  private tickTimerId: number = -1;
  private lastA11yRevision: number = -1;

  @State a11ySummary: string = 'Ironside Surface';
  @State a11yFocusedLabel: string = '';
  @State imeProxyText: string = '';
  @StorageProp('currentColorMode') @Watch('onColorModeChange') currentColorMode: number = 1;

  aboutToAppear(): void {
    this.alive = true;
    this.clockStartMs = Date.now();
    ironsideNative.setDisplayScale(vp2px(1));
    ironsideNative.createTodoKernel();
    this.syncColorScheme();
    this.registerImeListeners();
    // N-API bridge delivers worker wakeups via `napi_call_threadsafe_function(..., napi_tsfn_nonblocking)`.
    // Never synchronously block the ArkUI main thread inside the native callback.
    ironsideNative.registerRedrawCallback(() => {
      if (!this.alive) {
        return;
      }
      this.syncAndRenderWithBridges();
      this.ensureAnimationTickLoop();
    });
  }

  onPageShow(): void {
    ironsideNative.resumeSurface();
    this.syncAndRenderWithBridges();
    this.ensureAnimationTickLoop();
  }

  onPageHide(): void {
    this.stopAnimationTickLoop();
    this.detachIme();
    // Clears focus, releases active EditLeases, and drops GPU surface while keeping KernelHandle alive.
    ironsideNative.onBackground();
  }

  aboutToDisappear(): void {
    this.alive = false;
    this.stopAnimationTickLoop();
    this.unregisterImeListeners();
    this.detachIme();
    ironsideNative.clearRedrawCallback();
    ironsideNative.clearHapticCallback();
    ironsideNative.destroy();
  }

  onColorModeChange(): void {
    this.syncColorScheme();
  }

  private syncColorScheme(): void {
    // OHOS ConfigurationConstant.ColorMode: COLOR_MODE_DARK = 0, COLOR_MODE_LIGHT = 1
    const isDark = this.currentColorMode === 0;
    if (ironsideNative.setSystemColorScheme(isDark) === 1) {
      this.syncAndRenderWithBridges();
    }
  }

  private syncAndRenderWithBridges(): void {
    ironsideNative.syncAndRender();
    this.syncSoftKeyboardBridge();
    this.syncAccessibilitySnapshot();
  }

  // MARK: - @kit.IMEKit & ArkUI TextInput Bridge Hooks

  private registerImeListeners(): void {
    try {
      this.imeController.on('insertText', (text: string) => {
        if (!this.alive || text.length === 0) {
          return;
        }
        this.updateImePreedit('', -1, -1);
        this.commitImeText(text);
      });
      this.imeController.on('deleteLeft', (length: number) => {
        if (!this.alive) {
          return;
        }
        const steps = Math.max(1, length);
        for (let i = 0; i < steps; i++) {
          this.dispatchBackspace();
        }
      });
      this.imeController.on('sendFunctionKey', (functionKey: inputMethod.FunctionKey) => {
        if (!this.alive) {
          return;
        }
        if (functionKey.enterKeyType !== inputMethod.EnterKeyType.UNSPECIFIED) {
          this.dispatchSubmit();
        }
      });
      this.imeController.on('setPreviewText', (text: string, range: inputMethod.Range) => {
        if (!this.alive) {
          return;
        }
        this.updateImePreedit(text, range.start, range.end);
      });
      this.imeController.on('finishTextPreview', () => {
        if (!this.alive) {
          return;
        }
        this.updateImePreedit('', -1, -1);
      });
    } catch {
      // Fallback hidden TextInput hook below handles IME input when preview hooks are unavailable.
    }
  }

  private unregisterImeListeners(): void {
    try {
      this.imeController.off('insertText');
      this.imeController.off('deleteLeft');
      this.imeController.off('sendFunctionKey');
      this.imeController.off('setPreviewText');
      this.imeController.off('finishTextPreview');
    } catch {
      // Ignore cleanup errors on partial SDK runtimes.
    }
  }

  private syncSoftKeyboardBridge(): void {
    const shouldShow = ironsideNative.softKeyboardVisible();
    if (shouldShow && !this.imeAttached) {
      this.attachIme();
    } else if (!shouldShow && this.imeAttached) {
      this.detachIme();
    }
  }

  private attachIme(): void {
    const textConfig: inputMethod.TextConfig = {
      inputAttribute: {
        textInputType: inputMethod.TextInputType.TEXT,
        enterKeyType: inputMethod.EnterKeyType.DONE,
      },
    };
    this.imeController.attach(true, textConfig)
      .then(() => {
        this.imeAttached = true;
      })
      .catch(() => {
        this.imeAttached = false;
      });
  }

  private detachIme(): void {
    if (!this.imeAttached) {
      return;
    }
    this.imeAttached = false;
    this.imeController.detach().catch(() => {});
  }

  updateSafeAreaInsets(top: number, right: number, bottom: number, left: number): void {
    ironsideNative.setSafeAreaInsets(top, right, bottom, left);
    this.syncAndRenderWithBridges();
  }

  updateSoftKeyboardHeight(logicalHeight: number): void {
    ironsideNative.setSoftKeyboardHeight(logicalHeight);
    this.syncAndRenderWithBridges();
  }

  commitImeText(text: string): void {
    ironsideNative.onTextInput(text);
    this.syncAndRenderWithBridges();
  }

  updateImePreedit(text: string, cursorStart: number = -1, cursorEnd: number = -1): void {
    ironsideNative.onImePreedit(text, cursorStart, cursorEnd);
    this.syncAndRenderWithBridges();
  }

  dispatchBackspace(): void {
    ironsideNative.onBackspace();
    this.syncAndRenderWithBridges();
  }

  dispatchSubmit(): void {
    ironsideNative.onSubmit();
    this.syncAndRenderWithBridges();
  }

  dispatchSpecialKey(keyCode: number): void {
    ironsideNative.onKeySpecial(keyCode);
    this.syncAndRenderWithBridges();
  }

  // MARK: - Accessibility Snapshot & Action Dispatch Bridge

  exportA11ySnapshotJson(): string | null {
    return ironsideNative.exportA11ySnapshotJson();
  }

  dispatchA11yActionJson(actionJson: string): number {
    const rc = ironsideNative.dispatchA11yActionJson(actionJson);
    if (rc === 0) {
      this.syncAndRenderWithBridges();
    }
    return rc;
  }

  dispatchA11yAction(request: IronsideA11yActionRequest): number {
    return this.dispatchA11yActionJson(JSON.stringify(request));
  }

  private syncAccessibilitySnapshot(): void {
    const rawJson = this.exportA11ySnapshotJson();
    if (!rawJson) {
      return;
    }
    try {
      const snapshot = JSON.parse(rawJson) as IronsideA11ySnapshot;
      if (snapshot.revision === this.lastA11yRevision) {
        return;
      }
      this.lastA11yRevision = snapshot.revision;
      const focused = snapshot.focus_id !== undefined
        ? snapshot.nodes.find((node: IronsideA11yNode) => node.id === snapshot.focus_id)
        : undefined;
      this.a11yFocusedLabel = focused?.label ?? focused?.description ?? '';
      const labels: string[] = [];
      for (const node of snapshot.nodes) {
        if (node.label && node.label.length > 0) {
          labels.push(node.label);
        }
      }
      this.a11ySummary = labels.length > 0 ? labels.join(', ') : 'Ironside Surface';
    } catch {
      // Ignore malformed snapshots.
    }
  }

  queryPendingApprovalsJson(): string {
    return ironsideNative.pendingApprovalsJson();
  }

  submitApprovalDecision(approvalId: number, approve: boolean, reason: string = ''): number {
    const rc = ironsideNative.decideApproval(approvalId, approve, reason);
    this.syncAndRenderWithBridges();
    return rc;
  }

  private currentTimestampMs(): number {
    return Math.max(0, Date.now() - this.clockStartMs);
  }

  private ensureAnimationTickLoop(): void {
    if (!this.alive || this.tickTimerId !== -1) {
      return;
    }
    if (ironsideNative.nextDeadlineMs() < 0) {
      return;
    }
    this.tickTimerId = setInterval(() => {
      if (!this.alive) {
        this.stopAnimationTickLoop();
        return;
      }
      if (ironsideNative.advanceTime(this.currentTimestampMs()) === 1) {
        this.syncAndRenderWithBridges();
      }
      if (ironsideNative.nextDeadlineMs() < 0) {
        this.stopAnimationTickLoop();
      }
    }, 16);
  }

  private stopAnimationTickLoop(): void {
    if (this.tickTimerId !== -1) {
      clearInterval(this.tickTimerId);
      this.tickTimerId = -1;
    }
  }

  build() {
    Stack() {
      // Zero-size ArkUI TextInput fallback hook for system IME & screen-reader focus interop.
      TextInput({ text: this.imeProxyText })
        .width(0)
        .height(0)
        .opacity(0)
        .onChange((value: string) => {
          if (value.length > 0) {
            this.commitImeText(value);
            this.imeProxyText = '';
          }
        })
        .onSubmit(() => {
          this.dispatchSubmit();
        })

      XComponent({
        id: 'ironside_xcomponent',
        type: XComponentType.SURFACE,
        libraryname: 'ironside_napi',
        controller: this.xComponentController,
      })
        .width('100%')
        .height('100%')
        .accessibilityText(this.a11ySummary)
        .accessibilityDescription(this.a11yFocusedLabel)
        .onTouch((event: TouchEvent) => {
          const nowMs = this.currentTimestampMs();
          let dirty = false;
          if (event.touches.length <= 1) {
            const touch = event.changedTouches[0] ?? event.touches[0];
            if (touch) {
              dirty = ironsideNative.onTouchAt(
                touch.type,
                vp2px(touch.x),
                vp2px(touch.y),
                nowMs
              ) === 1;
            }
          } else {
            for (const touch of event.changedTouches) {
              if (
                ironsideNative.onMultiTouch(
                  touch.id,
                  touch.type,
                  vp2px(touch.x),
                  vp2px(touch.y),
                  nowMs
                ) === 1
              ) {
                dirty = true;
              }
            }
          }
          if (dirty) {
            this.syncAndRenderWithBridges();
          }
          this.ensureAnimationTickLoop();
        })
    }
    .width('100%')
    .height('100%')
  }
}
