# Ironside TypeScript Plugin Template (`componentize-js`)

使用 TypeScript 编写 Ironside 插件，并通过 `@bytecodealliance/componentize-js`（`jco componentize`）编译为符合 `ironside:plugin@0.2.0` WIT 契约的 WASI Preview 2 Component（`.wasm`）。

## 前置依赖

- Node.js >= 20
- npm / pnpm

## 构建步骤

```bash
npm install
npm run build
```

构建完成后将生成 `dist/plugin.wasm`，与 `ironside-plugin.toml` 放置在同一插件目录下即可加载到 Ironside 宿主。

## WIT 契约真源

- `../../../crates/extras/plugin-spec/wit/ironside-plugin.wit`
- 可通过 `jco types ../../../crates/extras/plugin-spec/wit -o src/generated` 生成精确的 TypeScript `.d.ts` 绑定。
