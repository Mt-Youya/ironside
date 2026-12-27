# ESP32 Bare-Metal `#![no_std]` Hardware Preview Bridge (`esp-hal 1.3.0`)

Flash this lightweight bridge firmware **once** to your ESP32-S3 or ESP32-C3 board, then iterate Ironside UI code in sub-second cycles with `is dev --target esp32` without reflashing Flash.

## Authoritative Ecosystem Baseline

- `esp-hal 1.3.0` (`#![no_std]`)
- `embedded-hal 1.0.0` & `embedded-io 0.7.1`
- `embedded-graphics-core 0.4.1`, `mipidsi 0.10.0` (MIPI DBI-2 / DCS ST7789 & ILI9341), `ssd1306 0.10.0`
- `espflash 4.7.0`
- `ironside-render-embedded` (`default-features = false`, zero heap allocation, COBS + IEEE Std 802.3-2022 / ISO/IEC 13239 CRC-32 + O(1) RLE)

## Quick Start

```bash
# 1. Inspect local toolchain & serial ports
is --json doctor --target esp32
is --json hardware list

# 2. Preview flash plan safely before touching Flash
is --json hardware flash-bridge ./platform-shells/embedded/esp32/bridge-esp-hal --device <id> --dry-run

# 3. Start zero-reflash live hardware development loop
is dev --target esp32 --device <id> --transport serial --baud 921600
```
