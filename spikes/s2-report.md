# Spike S2 实测报告：Tauri v2 `Channel` 二进制帧、Canvas 虚拟网格与 ARIA 镜像（→ ADR-0008）

- **对应任务**：`P0-T4`（[实施计划](../docs/implementation-plan.md)）
- **关联决策与契约**：[ADR-0008](../docs/adr.md#adr-0008) · [ADR-0012](../docs/adr.md#adr-0012) · [架构 §5.3](../docs/architecture.md)
- **原型代码**：[`spikes/s2-grid/`](./s2-grid/package.json)（[`tile.rs`](./s2-grid/src-tauri/src/tile.rs) · [`main.rs`](./s2-grid/src-tauri/src/main.rs) · [`binary-codec.ts`](./s2-grid/src/binary-codec.ts) · [`canvas-grid.ts`](./s2-grid/src/canvas-grid.ts) · [`aria-mirror.ts`](./s2-grid/src/aria-mirror.ts) · [`codec-and-aria.mjs`](./s2-grid/tests/codec-and-aria.mjs)）
- **测试日期**：2026-12-26（macOS 27.3.1 / Apple M5 Max / `WKWebView`）· 2026-12-27（Windows 11 Build `22631` / `PC-DOULABEN` / RTX 3060 / `WebView2 159.0.4402.78`）· `rustc 1.100.0` / `tauri 2.13.1` / `polars-core 0.55.2`

---

## 1. 结论摘要与 ADR-0008 裁决

| 验收项 | ADR-0008 量化目标 | macOS Apple M5 Max `WKWebView` 实测 | Windows 11 `PC-DOULABEN` `WebView2` 实测 | 判定 |
|---|---|---|---|---|
| 1M × 18 列 CSV 内存加载（Polars） | 秒级就绪 | **`164.76 ms`** | **`163.54 ms`** | **PASS** |
| 单瓦片往返耗时 RTT（200 次随机瓦片） | **`≤ 4 ms`** | `Channel`：**`p95 = 1 ms` / `mean = 0.62 ms`**；JSON：**`p95 = 1 ms` / `mean = 0.41 ms`** | `Channel`：**`p95 = 2 ms` / `mean = 1.845 ms`**（`max = 3.9 ms`）；JSON：**`p95 = 1 ms` / `mean = 0.926 ms`** | **PASS** |
| 10 s 连续快速滚动帧时间（1M 行） | macOS/Windows `p95 ≤ 16.7 ms`（60 fps） | **`60.04 FPS`**（`601` 帧，`25,242` 行，`p95 = 17 ms`*，`max = 23 ms`，**`0` 帧超 `25 ms`**） | **`144.06 FPS`**（`1,441` 帧，`60,522` 行，`p50 = 6.9 ms` / **`p95 = 7.1 ms`** / `p99 = 7.1 ms` / `max = 7.3 ms`，**`0` 帧超 `16.7 ms`**） | **PASS** |
| 方向预取 `±2` 屏 + 前端 LRU 命中率 | 无阻塞滚动绘制 | **`26,234 hits / 0 misses`（`100.0%`）**，`2,399` 瓦片预取 | **`65,953 hits / 99 misses`（`99.85%`）**，`5,751` 瓦片预取 | **PASS** |
| 藏文行自适应行高（`ADR-0012`） | `≥ 32px` | `rowIndex = 4`：`tibetan_row_mask = true`，行高 **`34px`** | `rowIndex = 4`：`tibetan_row_mask = true`，行高 **`34px`** | **PASS** |
| 视觉隐藏 ARIA `role="grid"` 镜像 DOM | 准确暴露坐标、值与公式 | `aria-rowcount="1000001"`、`aria-colcount="18"`、挂载 **`24`** 行；**VoiceOver 人工读屏实测 `M2` 播报准确** | `aria-rowcount="1000001"`、`aria-colcount="18"`、挂载 **`25`** 行；**NVDA `2026.3` 人工读屏实测 `M2` 播报准确** | **PASS（VoiceOver + NVDA 双端签收）** |

### 两项关键实测发现（传递给 Phase 2 桌面端实现）

1. **Tauri v2.13.1 `Channel<InvokeResponseBody::Raw>` 在 macOS WKWebView 与 Windows WebView2 下均发生 `number[]` 装箱**：
   - 实测 `channel.onmessage` 收到的 JS 类型在双平台均为 **`Array(19580)`** 而非零拷贝 `ArrayBuffer`；
   - 因此尽管 `Channel` 单瓦片往返 `p95` 在双平台（macOS `1 ms` / Windows `2 ms`）均远优于 `4 ms` 上限，但 `mean`（macOS `0.62 ms` / Windows `1.845 ms`）慢于直接 JSON `invoke`（macOS `0.41 ms` / Windows `0.926 ms`）。
   - **Phase 2 正式实现建议**：改用 `tauri::ipc::Response::new(bytes)` 或自定义 URI Scheme（如 `raben-tile://`）返回二进制帧，并保留 `Channel` + 运行时类型断言确认浏览器真正收到 `ArrayBuffer`，以消除每瓦片 `~19 KB` 的 JS 数组装箱开销。
2. **固定 8 字节/格索引表在短文本/空值密集 CSV 下体积高于 JSON**：
   - 实测首屏 `64 × 18`（`1,152` 格）帧体积：自定义固定索引二进制 **`19,580 B`** vs JSON **`16,351 B`**（**`1.197×`**），原因是固定 `8 B/格` 索引表本身占 **`9,216 B`**，而空单元格在 JSON 中仅占 3 字节。
   - **Phase 2 正式实现建议**：视口帧协议改为紧凑列式布局（如字典编码枚举列 + `u16` 偏移/长度 + 空值位图）或 Arrow IPC，确保二进制帧体积严格小于 JSON 且支持零拷贝视图。

---

## 2. IPC 对比：JSON `invoke` vs Tauri v2 `Channel` 二进制帧（200 次随机瓦片）

数据来源：[`spikes/s2-grid/src-tauri/target/release/s2-grid`](./s2-grid/src-tauri/src/main.rs) 在 `RABEN_S2_AUTOBENCH=1` 模式下对 `spikes/fixtures/sales_1m.csv` 实测（每轮按步长 `7` 跨瓦片随机取样，双方均预热 1 次）。

| 指标 | `fetch_tile_json`（JSON `invoke`） | `fetch_tile_binary_channel`（`RFTL v1`） |
|---|---:|---:|
| 首瓦片载荷字节数 | **`16,351 B`** | `19,580 B`（`1.197×`） |
| 实收 JS 对象类型 | 反序列化 JS 对象 | **`Array(19580)`**（非零拷贝 `ArrayBuffer`） |
| RTT `p50` | `0 ms`* | `1 ms`* |
| RTT `p95` | **`1 ms`** | **`1 ms`** |
| RTT `p99` | `1 ms` | `1 ms` |
| RTT `max` | `2 ms` | `2 ms` |
| RTT `mean` | **`0.41 ms`** | `0.62 ms` |
| 客户端解码 `mean` / `p95` | 内置于 IPC | **`0.005 ms` / `0 ms`** |

> *注：macOS WebKit 出于反指纹隐私策略将 `performance.now()` 量化为 `1 ms` 整数粒度，因此亚毫秒级操作显示为 `0 ms` 或 `1 ms`。

---

## 3. 10 秒连续快速滚动帧时间分布（macOS `WKWebView` GPU 实机）

- **测试条件**：窗口 `1280 × 768`（`devicePixelRatio = 2`），每帧滚动 `42` 行（约 `1.5` 帧跨越一个 `64` 行瓦片边界），触底自动折返，持续 `10,010 ms`。
- **实测结果**：
  - 总帧数 / 有效帧率：**`601` 帧 / `60.04 FPS`**
  - 扫过总行数：**`25,242` 行**
  - 后台 `stream_tiles_channel` 预取瓦片数：**`2,399` 个**
  - LRU 缓存命中：**`26,234 hits` / `0 misses`（`100.0%`）**
  - 帧时间分布：`mean = 16.654 ms` · `p50 = 17 ms` · `p95 = 17 ms` · `p99 = 18 ms` · `max = 23 ms`
  - 超 `16.7 ms` 帧数：`396`（全为 `1 ms` 整数量化下的 `17 ms` 正常 60 Hz 帧，有效 FPS 为 `60.04`）
  - **超 `25.0 ms` 掉帧数：`0`**

### Windows 11 `WebView2` 真机实测（`PC-DOULABEN`，2026-12-27）

- **测试条件**：Windows 11 专业版 Build `22631`、NVIDIA GeForce RTX 3060（144 Hz）、WebView2 `159.0.4402.78`（`Edg/159.0.0.0`），视口 `1281 × 801`（`devicePixelRatio = 1.146`），交互式 Session 1 实跑 `s2-grid.exe`（`RABEN_S2_AUTOBENCH=1`，`release` 单测 `3/3 passed`）。
- **IPC 对比（200 次随机瓦片）**：
  - `fetch_tile_binary_channel`（`19,580 B`，实收 `Array(19580)`）：`mean = 1.845 ms` · `p50 = 1.8 ms` · **`p95 = 2 ms`** · `p99 = 2.6 ms` · `max = 3.9 ms`（客户端解码 `mean = 0.021 ms` / `p95 = 0.1 ms`）
  - `fetch_tile_json`（`16,351 B`）：`mean = 0.926 ms` · `p50 = 0.9 ms` · **`p95 = 1 ms`** · `p99 = 1.1 ms` · `max = 1.2 ms`
- **10 s 连续快速滚动（`10,003 ms`）**：
  - 总帧数 / 有效帧率：**`1,441` 帧 / `144.06 FPS`**
  - 扫过总行数：**`60,522` 行**，后台预取 **`5,751`** 瓦片
  - LRU 缓存命中：**`65,953 hits` / `99 misses`（`99.85%`）**
  - 帧时间分布：`mean = 6.941 ms` · `p50 = 6.9 ms` · **`p95 = 7.1 ms`** · `p99 = 7.1 ms` · `max = 7.3 ms`
  - 超 `16.7 ms` 帧数：**`0`**；超 `25.0 ms` 掉帧数：**`0`**
- **NVDA `2026.3` 人工读屏签收（2026-12-27，`C:\Program Files\NVDA\nvda.exe`）**：
  - 方向键移动至公式格 **`M2`** 时，NVDA 准确播报 `"M2, 75869.64, formula =J2*K2*(1-L2)"`，键盘焦点与画布选中框同步；
  - 第 5 行 `ORD-0000005` 藏文显示清晰、无裁切（注：Windows OneCore / eSpeak NG 默认 TTS 语音包不含藏语发音库，藏文朗读取决于系统是否安装藏语 TTS）。

---

## 4. 无障碍 ARIA 镜像与藏文排版验证

- **ARIA `role="grid"` 实测快照**（活动单元格 `M2` = 第 `0` 行第 `12` 列，含预设公式 override）：
  - `role = "grid"`，`aria-rowcount = "1000001"`（含表头行），`aria-colcount = "18"`
  - 仅挂载当前视口 **`24`** 个 `[role="row"]` DOM 节点（零全表 DOM 爆炸）
  - 活动单元格：`role = "gridcell"`、`aria-colindex = "13"`、`aria-label = "M2, 75869.64, formula =J2*K2*(1-L2)"`
  - 说明：按 WAI-ARIA Grid 规范，`aria-rowindex` 挂载在父级 `[role="row"]` 元素上（`aria-rowindex = "2"`），因此 `main.ts` 直接查 `gridcell` 属性返回 `null` 属预期。
- **藏文自适应行高实测**：
  - `ORD-0000005`（`rowIndex = 4`）含藏文客户名 `ཧཱུྃ་བསྒྲུབས་པའི་ཡིག་ཆ`；
  - 二进制帧头 `tibetan_row_mask` 第 `4` 位置 `1`，前端 `getRowHeight(4)` 返回 **`34px`**（满足 `ADR-0012 ≥ 32px`）。
- **双端人工读屏签收（2026-12-27）**：**macOS VoiceOver** 与 **Windows 11 NVDA `2026.3`** 均已人工验证通过——方向键移至公式格 `M2` 时准确播报 `"M2, 75869.64, formula =J2*K2*(1-L2)"`，焦点与画布高亮框同步，第 5 行藏文渲染清晰无裁切（藏文朗读取决于系统是否安装藏语 TTS 语音包）。
- **IME 安全输入与 macOS 实测截图（2026-12-27）**：内联 `<input>` 已接入 `compositionstart` / `compositionend` 状态锁，避免藏文/CJK 组合态被 `Enter`/`blur` 误提交；macOS 桌面端 `WKWebView` 实测在 Sheet `D3` 公式栏输入 `སོགས་ཡོད།`，同步渲染 Canvas 与 DOM 表格（`བོད་ཡིག`、`སོགས་ཡོད།`、`ལྷས`）均清晰无裁切，截图已存档至 [`macos-tibetan-ime-sheet.png`](./evidence/macos-tibetan-ime-sheet.png)。Windows / Linux 藏文 IME 截图留待轨道 B 补齐。

---

## 5. 质量门禁与 `P0-T5` 轨道 B 待签收项

### 已通过自动化门禁
- `npm --prefix spikes/s2-grid run build`（`tsc --noEmit && vite build`）：**`0` 错误**（`dist/index.html` + `23.12 kB` JS bundle）
- `node --test spikes/s2-grid/tests/codec-and-aria.mjs`：**`4/4 passed`**
- `cargo fmt --manifest-path spikes/s2-grid/src-tauri/Cargo.toml --check`：**`0` 差异**
- `cargo clippy --manifest-path spikes/s2-grid/src-tauri/Cargo.toml --all-targets -- -D warnings`：**`0` 告警**
- `cargo test --manifest-path spikes/s2-grid/src-tauri/Cargo.toml --release`：**`3/3 passed`**
- macOS Apple M5 Max `WKWebView` 实机 `RABEN_S2_AUTOBENCH=1`：**`exit 0`**

### `P0-T5` 轨道 B 待跨平台真机 / 人工签收项
- [x] Windows 11 `WebView2` 10 s 连续滚动基准（目标 `p95 ≤ 16.7 ms`）与单瓦片 RTT（`≤ 4 ms`）——2026-12-27 于 `PC-DOULABEN` 实测通过（`144.06 FPS`、`p95 = 7.1 ms`、`0` 帧超 `16.7 ms`、`Channel p95 = 2 ms` / JSON `p95 = 1 ms`）
- [ ] Ubuntu 24.04 `WebKitGTK 4.1` 10 s 连续滚动基准（目标 `p95 ≤ 25 ms`）与无头 `xvfb-run` 功能烟雾验证
- [x] macOS VoiceOver 与 Windows NVDA 手工读屏核对（2026-12-27 双端真机签收通过，`M2` 播报与焦点同步准确）
- [ ] 三平台系统藏文 IME 组合输入与深叠加字体渲染截图存档（**macOS 已于 2026-12-27 签收存档** [`macos-tibetan-ime-sheet.png`](./evidence/macos-tibetan-ime-sheet.png)；待 Windows / Linux 截图）
