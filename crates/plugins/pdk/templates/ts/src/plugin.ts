/**
 * Starter Ironside plugin implementing `ironside:plugin@0.2.0` in TypeScript.
 *
 * Host imports are resolved by `componentize-js` against the WIT contract:
 * `../../../crates/extras/plugin-spec/wit/ironside-plugin.wit`.
 */

export interface PluginContext {
  pluginId: string;
  hostApiVersion: string;
  grantedCapabilities: string[];
}

export interface EventEnvelope {
  topic: string;
  sourcePlugin?: string;
  payloadJson: string;
  timestampMs: bigint;
}

export interface HostDiagnostics {
  log(level: "trace" | "debug" | "info" | "warn" | "error", message: string): void;
}

export interface HostExtensionRegistry {
  registerContribution(spec: { extensionPoint: string; dataJson: string }): string;
  unregisterContribution(contributionId: string): void;
}

let pluginId = "dev.ironside.ts-template";
let contributionId: string | undefined;

/**
 * Standard `ironside:plugin/lifecycle` exports.
 *
 * When compiled with `jco componentize`, replace the optional `host` hooks below with
 * direct WIT module imports (`import { log } from "ironside:plugin/diagnostics@0.2.0"`).
 */
export const lifecycle = {
  onInit(ctx: PluginContext): void {
    pluginId = ctx.pluginId;
  },

  onActivate(): void {
    // Example: register a contribution or read semantic state via imported WIT interfaces.
    contributionId = `${pluginId}:status`;
  },

  onDeactivate(): void {
    contributionId = undefined;
  },

  onUnload(): void {
    contributionId = undefined;
  },
};

export const eventHandler = {
  onEvent(event: EventEnvelope): void {
    if (event.topic === "ts_template.ping") {
      // Handle incoming bus event.
      void contributionId;
    }
  },
};
