# ironside-devtools

Publishable developer tools library and `ironside-inspector` CLI/TUI binary for [Ironside](https://github.com/yundu-ai/ironside) (ADR-0019).

## Capabilities

- **`TerminalPrettySink`**: ANSI-colored, layer-tagged, indented `DebugSink` implementation writing to any `std::io::Write` (defaulting to stderr).
- **`.ironside-trace` NDJSON & Perfetto export**: `TraceRecorder`, `read_trace_ndjson`, and `export_chrome_trace_json` producing Chrome Trace Event JSON directly openable in [Perfetto](https://ui.perfetto.dev) and `chrome://tracing`.
- **Read-only Revision time-travel**: `TimeTravelReplayer` replays `&[ActionLogEntry]` into a fresh headless `AgentKernel<A>` up to any target `Revision` without mutating a live app.
- **Local process discovery**: `DiscoveryRegistry` manages per-PID JSON descriptors (`pid`, `app_name`, Unix socket / Windows named pipe `endpoint`).
- **`ironside-inspector` CLI & TUI**: Subcommands `list`, `trace-export`, `trace-summary`, `inspect-snapshot`, and `tui` (built with `ironside-widget` + `ironside-render-terminal`).

## CLI Examples

```bash
# List running Debug Mode apps
ironside-inspector list

# Export NDJSON trace to Perfetto / Chrome Trace JSON
ironside-inspector trace-export app.ironside-trace app.perfetto.json

# Print per-layer event counts and durations
ironside-inspector trace-summary app.ironside-trace

# Inspect an ActionLog up to Revision 3
ironside-inspector inspect-snapshot actions.ndjson --revision 3

# Launch the TUI inspector (or render one frame headlessly)
ironside-inspector tui --headless-render
```

## License

Licensed under the [Apache License 2.0](https://github.com/yundu-ai/ironside/blob/main/LICENSE).
