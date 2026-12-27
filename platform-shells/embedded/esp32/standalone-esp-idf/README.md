# ESP32 Standalone Production Firmware (`esp-idf-svc 0.54.2`, Seventh Native Target)

Production firmware template for running Ironside UI **completely offline on ESP32-S3 / ESP32-P4** without a host PC.

- Zero `ironside-devtools`, zero `ironside-debug`, zero Preview residue (audited by `cargo run -p ironside-xtask -- audit`).
- Zero Web DOM / WebView / `winit` / `wgpu`.
- Uses `ironside-render-embedded` (`features = ["scene"]`) to rasterize `RenderScene` into bounded DMA strip tiles matching MIPI DBI-2 (`Rgb565Be`) or SSD1306 (`Mono1VerticalPage`).
