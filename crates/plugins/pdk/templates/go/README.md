# Ironside Go Plugin Template (TinyGo WASI Preview 2)

使用 Go（TinyGo >= 0.35）编写 Ironside 插件，编译为符合 `ironside:plugin@0.2.0` WIT 契约的 WASI Preview 2 Component（`.wasm`）。

## 前置依赖

- Go >= 1.24
- TinyGo >= 0.35（支持 `-target=wasip2` 与 `-wit-package`）
- `go.bytecodealliance.org/cmd/wit-bindgen-go`

## 生成 WIT 绑定与构建

```bash
# 1. 从 WIT 契约真源生成 Go 绑定
wit-bindgen-go generate \
  --world ironside-plugin \
  --out internal/bindings \
  ../../../crates/extras/plugin-spec/wit

# 2. 编译为 WASI Preview 2 Component
mkdir -p dist
tinygo build \
  -target=wasip2 \
  -wit-package ../../../crates/extras/plugin-spec/wit \
  -wit-world ironside-plugin \
  -o dist/plugin.wasm \
  .
```

将 `dist/plugin.wasm` 与 `ironside-plugin.toml` 放置在同一插件目录下即可由 Ironside 宿主加载。
