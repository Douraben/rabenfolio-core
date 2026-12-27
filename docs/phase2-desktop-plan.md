# RabenFolio 开发实施方案 v1.1（Phase 2.0 桌面审阅器 · `apps/desktop/`）

> **基线版本**：`v1.1（对齐 Architecture & Contracts v1.0 · Theme Tokens v1.4.1 · Desktop UI Blueprint v1.5 · 补齐全部跨层内核衔接任务与 Spike S2 修正）`  
> **执行指引**：本方案规划 Phase 2.0 为期 **12 周** 的桌面审阅器（商业首版）研发 WBS、前后端模块边界及开源内核衔接子任务（`P2-T2a`、`P2-T3a`、`P2-T5a`、`P2-T8a`），严格维持 Open-Core 双 Cargo Workspace 物理隔离。待办项使用 `- [ ]` 复选框追踪；`P2-T1` 骨架已落地并完成加固。  
> **路径约定**：因公开开源镜像（[`scripts/verify_open_core_export.sh`](../scripts/verify_open_core_export.sh)）不含闭源目录 `apps/desktop/`，本文所有指向 `apps/desktop/...` 的路径一律使用行内代码反引号而非 Markdown 超链接，确保导出树通过 [`scripts/check_doc_links.py`](../scripts/check_doc_links.py)。

**Goal（目标）**：在 12 周内交付面向 AI Agent 协同审阅的跨平台桌面工作台 **`RabenFolio`**（`apps/desktop/`），同时补齐 `crates/*` 内核中面向桌面端的 4 项开源衔接能力，完成 Start Center（三平台持久路径一键 MCP 注册）、ChangeSet 可视化与完整大表结构化 Diff 审阅、Doc/Sheet/Deck 三格式轻编辑与实时预览、统一打印预览（`Cmd/Ctrl + P`）、8 套官方主题、Pro Brand Kit（4 款封面模板 + 水印 + 双版 Logo）、Ed25519 离线 Soft Gate（含 `RABEN_BUILD_RELEASED_AT`）、藏文（`bo`）一等内容编辑/排版，以及首批 3 种界面语言（`en` / `zh-CN` / `es`）。

**Architecture（架构路径）**：闭源桌面端 `apps/desktop/src-tauri/` 设为**独立 Cargo `[workspace]`**（维护专属 `Cargo.lock`，`publish = false`，专有许可 `LicenseRef-RabenFolio-Proprietary`），以 3 层相对路径依赖 `../../../crates/raben-core` 与 `../../../crates/raben-ipc`；所有商业扩展能力（`ThemeProvider`、`BrandProvider`、`DeliveryHook`）严格经 Trait 由 `apps/desktop/src-tauri/src/providers.rs` 注入，保持开源内核零 GUI、零授权、零水印。前端采用 `React 19 + TypeScript + Tailwind v4 + Zustand + CodeMirror 6 + HTML5 Canvas 64×32 虚拟网格`，通过 Tauri Command JSON、零拷贝二进制瓦片响应（`tauri::ipc::Response` / `raben-tile://`）、`raben-ipc` 本地事件桥（Unix Socket + Windows Named Pipe）与无特权沙箱 `<iframe>` 四条隔离通道协作。

**Tech Stack（技术栈）**：Tauri `2.13.1`（`tauri-build 2.8.1`，Rust Edition `2024` / MSRV `1.98.0` / 固定 `rustc 1.100.0`）、`ed25519-dalek 2.2`、`base64 0.23`、`dirs 7`、`sha2 0.10`；前端 `React 19`、`TypeScript 5.8+`、`Vite 6`、`Tailwind CSS v4`、`Zustand 5`、`@tauri-apps/api 2`、`Vitest`、`jsdom`、`@testing-library/react`（后续任务按需引入 `CodeMirror 6` 与 `axe-core`）。

**Spec（权威规格依据）**：
- 主规格书：[`architecture.md`](./architecture.md)（§5.2–§5.5、§8.1、§9–§12）
- 架构决策：[`adr.md`](./adr.md)（[`#adr-0001`](./adr.md#adr-0001)、[`#adr-0004`](./adr.md#adr-0004)、[`#adr-0006`](./adr.md#adr-0006)、[`#adr-0007`](./adr.md#adr-0007)、[`#adr-0008`](./adr.md#adr-0008)、[`#adr-0009`](./adr.md#adr-0009)、[`#adr-0010`](./adr.md#adr-0010)、[`#adr-0011`](./adr.md#adr-0011)、[`#adr-0012`](./adr.md#adr-0012)）
- 工程契约：[`01-storage-and-formula-contract.md`](./contracts/01-storage-and-formula-contract.md) · [`02-mcp-changeset-ipc-contract.md`](./contracts/02-mcp-changeset-ipc-contract.md) · [`03-pipeline-i18n-shipping-contract.md`](./contracts/03-pipeline-i18n-shipping-contract.md) · [`04-engineering-and-release-contract.md`](./contracts/04-engineering-and-release-contract.md)
- 设计系统与基线：[`design-system.md`](./design-system.md) · [`../assets/themes/tokens.json`](../assets/themes/tokens.json) · [`implementation-plan.md`](./implementation-plan.md) · [`release-readiness.md`](./release-readiness.md) · [`../AGENTS.md`](../AGENTS.md) · [`../NOTICE`](../NOTICE)

---

## 1. Global Constraints（全局工程红线）

以下 10 条硬约束隐式适用于本计划每一项任务：

1. **双 Cargo Workspace 物理隔离（[`ADR-0001`](./adr.md#adr-0001)）**：根 `Cargo.toml` / `Cargo.lock` 保持 100% 纯开源 `crates/*`；`apps/desktop/src-tauri/` 独立 `[workspace]` 并维护自己的 `Cargo.lock`；`scripts/verify_open_core_export.sh` 断言公开导出树零 `apps/desktop/` 残留。
2. **内核零授权/零水印/零 GUI 侵入（[`ADR-0011`](./adr.md#adr-0011)）**：`raben-core` 不包含任何 License 校验、水印开关或 Tauri 依赖；Pro 主题、Brand Kit 与交付钩子仅能通过 `ThemeProvider` / `BrandProvider` / `DeliveryHook` 从桌面端注入。
3. **Design Tokens SSOT、品牌真品隔离与对比度门禁（[`ADR-0009`](./adr.md#adr-0009)、[`design-system.md`](./design-system.md)）**：前端仅直接引用 [`../assets/themes/tokens.json`](../assets/themes/tokens.json) 生成的 `assets/themes/tokens.css` 与 `--rf-*` 变量；`--rf-accent` / `--rf-fmt-*` / `--rf-chart-*` 仅作填充/圆点/图形色（文字与无底色选中框必须使用 `--rf-accent-text`，交互控件边框使用 `--rf-border-control >= 3:1`）；最小字号 `12px`；数值统一启用 `tabular-nums`；暗色主题纸面视图与 `Ink-Saver` 图表/语义表格自动重映射至 `data-rf-theme="lapis-sand"`；官方 Logo 严格复用 `assets/branding/svg/logo-mono.svg`（顶栏小尺寸）与 `logo-mark.svg` / `logo-glyph.svg`（`>= 48px`，保留 `rfMark-*` / `rfGlyph-*` 隔离 `<defs>`）。
4. **预览与导出特权隔离（[`契约 03 §1.4 / §1.6`](./contracts/03-pipeline-i18n-shipping-contract.md)）**：Deck 与 HTML 预览运行在无 Tauri `invoke` 特权的 `<iframe sandbox="allow-scripts">` 中，配严格 CSP 与白名单 `postMessage`；ChangeSet `preview/{op_id}` 无条件剥离脚本。
5. **随包 `raben` CLI 持久路径与 Flatpak 自更新隔离（[`契约 03 §4.2`](./contracts/03-pipeline-i18n-shipping-contract.md)）**：`tauri.conf.json` 声明 `bundle.externalBin: ["binaries/raben"]`；macOS 内嵌 `raben` 独立 Hardened Runtime 签名并软链至 `~/.local/bin/raben`；Linux `.AppImage` **严禁**将临时 FUSE 路径 `/tmp/.mount_*` 写入 MCP 宿主配置（统一安装/更新至 `~/.local/bin/raben`）；Linux `Flatpak` 统一写入 `flatpak run --command=raben dev.rabenfolio.RabenFolio` 并在编译期禁用 `desktop-updater` feature；Windows 二进制安装于 `%LOCALAPPDATA%\Programs\RabenFolio\raben.exe`，Claude Desktop 配置写入 `%APPDATA%\Claude\claude_desktop_config.json`（Roaming）；一键注册默认固定 `--write-mode review`。
6. **藏文（`bo`）一等内容排版硬护栏（[`ADR-0012`](./adr.md#adr-0012)）**：只要文本含 `U+0F00–U+0FFF` 或 `lang="bo"`（无论界面语言），强制 `line-height: 1.7`、光学字号 `1.08×`、Sheet 行高 `>= 32px`、字素簇光标与系统 IME 组合输入、`collation = "bo"` 基字排序、PDF `ToUnicode` 可复制文本层；**绝不对文档或 CSV 正文执行 Unicode NFC 改写**（NFC 仅用于索引/Slug 侧）。
7. **品牌名称统一、RTL 预留与首批 3 语界面（[`ADR-0007`](./adr.md#adr-0007)、[`契约 03 §2.4`](./contracts/03-pipeline-i18n-shipping-contract.md)）**：全部界面、窗口标题、安装包元数据统一固定为 **`RabenFolio`**；CSS 与 Tailwind 一律使用逻辑属性（`ps-*`/`pe-*`/`ms-*`/`me-*`/`border-s`/`border-e`/`text-start`/`text-end`），禁用物理左右方向；Phase 2.0 首批交付 `en` / `zh-CN` / `es` 词典，`bo` 界面缺失时按 `bo -> zh-CN -> en` 回退；首次启动默认跟随 OS `prefers-color-scheme`（暗色 `black-thangka` / 浅色 `lapis-sand`）与地区纸张（北美 `Letter`，其余 `A4`）。
8. **Ed25519 离线 Soft Gate 与永久回退（[`契约 03 §4.1 / §4.2.1`](./contracts/03-pipeline-i18n-shipping-contract.md)）**：桌面端内置当前与下一把 Ed25519 公钥（`key_id` 轮换）离线验签；签名规范字节流强制使用显式 `BTreeMap` 字典序，时间戳比较解析为 UTC `(epoch_secs, nanos)`；编译期嵌入 `RABEN_BUILD_RELEASED_AT`；过 `updates_until` 的新版本只提示、绝不自动安装；手动安装新版若 `RABEN_BUILD_RELEASED_AT > updates_until`，优雅降级 Free 并保留本地 License 文件；Free 用户始终可预览全部 Pro 主题与 Brand Kit。
9. **体积包络、零外链 CDN 与默认零遥测（[`契约 03 §2.2 / §4.3`](./contracts/03-pipeline-i18n-shipping-contract.md)）**：桌面安装包压缩后目标 `<= 25 MB`（Stretch）/ `<= 32 MB`（Ceiling）；零运行时外部 CDN 请求；默认 0 埋点、0 静默联网。
10. **无障碍不变式（[`design-system.md §4`](./design-system.md#accessibility-invariants)）**：`:focus-visible` 统一 `2px solid var(--rf-accent-text)`（`outline-offset: 2px`）；`F6` / `Shift+F6` 循环切换四区焦点（Sidebar → Main Stage → Inspector → StatusBar）；所有弹窗及 `F5` 全屏放映覆盖层声明 `role="dialog" aria-modal="true"`，经 `ModalDialogFrame` 锁定 `Tab` / `Shift+Tab` 焦点陷阱并在 `Esc` 关闭后精确还原触发焦点；Canvas 网格叠加 ARIA `role="grid"` 镜像；单字母放映快捷键 `B/W/G/L` 仅在放映覆盖层激活时生效（WCAG 2.1.4）。

---

## 2. Review Focus（高危失效模式与绑定测试）

1. **AppImage `/tmp/.mount_*` 临时路径、Windows `%LOCALAPPDATA%\Claude` 错位路径或 `--write-mode auto` 污染用户 MCP 宿主配置**：导致关闭窗口后 Claude Desktop / Cursor / Windsurf 失联或未授权静默改盘 → **绑定 `P2-T1` 与 `P2-T2`**。
2. **不可信 `.html` Deck 或 ChangeSet 预览逃逸 `<iframe>` 调用 Tauri 原生 `invoke` 或外发网络请求**：必须由 `sandbox="allow-scripts"`、严格 CSP 与净化端点阻断 → **绑定 `P2-T3` 与 `P2-T6`**。
3. **CodeMirror / Sheet 编辑器或受控输入对藏文 `U+0F00–U+0FFF` 正文静默执行 NFC 改写或固定行高裁切深叠加字形（`ཧཱུྃ`）**：破坏 `section_sha` / `base_hashes` 与可读性 → **绑定 `P2-T1`、`P2-T4` 与 `P2-T5`**。
4. **自动更新器在超过 `updates_until` 后静默升级锁死买断用户，或 Brand Kit 自定义主色在任意 8 套主题真实表面上对比度 `< 4.5:1`**：必须由编译期 `RABEN_BUILD_RELEASED_AT`、UTC 秒级比较与读取 `tokens.json` 全 8 主题校准器守护 → **绑定 `P2-T1` 与 `P2-T8`**。
5. **外部 CLI/MCP `Accept` 在桌面端存在未保存 `SheetEditOverlay` 编辑时改写 `(CSV, .meta.json)`**：导致静默覆盖或 Sidecar 撕裂 → **绑定 `P2-T2`、`P2-T3` 与 `P2-T5a/b`**。

---

## 3. Target Directory & Module Boundary Map（目录与模块边界）

### 3.1 目录拓扑

```text
RabenFolio/
├── crates/                                  # 开源 MIT OR Apache-2.0（根 Cargo.toml，零 GUI/授权）
│   ├── raben-core/                          # 工作区/沙箱/Doc/Sheet(+SheetEditOverlay)/Formula/Deck/Pipeline(+Provider)/ChangeSet(+Full Diff)/Snapshot
│   ├── raben-cli/                           # 开源 CLI（补齐 raben open 与 snapshot restore --cascade-recalc IPC 通知）
│   └── raben-ipc/                           # 私有 0700 Unix Socket + Windows Named Pipe（SID DACL）首帧鉴权 NDJSON 桥
└── apps/desktop/                            # 闭源专有商业壳（排除于根 Cargo.toml 与开源镜像）
    ├── package.json                         # @rabenfolio/desktop（React 19 + Tailwind v4 + Zustand + Vitest）
    ├── tsconfig.json
    ├── vite.config.ts                       # port 1420 + Tailwind v4 + jsdom Vitest
    ├── index.html                           # 零外链 CDN，标题固定 RabenFolio
    ├── README.md                            # 模块边界与本地开发命令
    ├── src/
    │   ├── vite-env.d.ts                    # Vite ?raw 资源类型声明
    │   ├── main.tsx                         # React 19 挂载入口
    │   ├── App.tsx                          # 根组件与启动初始化
    │   ├── styles/app.css                   # @import tokens.css + logical props + focus ring + Tibetan rules
    │   ├── themes/<id>/                     # P2-T8：闭源 Pro 主题包（tokens.css + templates/*.html）
    │   ├── i18n/
    │   │   ├── index.ts                     # translate(locale, key) 与 bo -> zh-CN -> en 回退
    │   │   └── locales/{en,zh-CN,es}.json   # 首批 3 语词典（CI/单测校验 Key 100% 齐平）
    │   ├── lib/
    │   │   ├── tibetan.ts                   # U+0F00-U+0FFF 检测、32px 行高计算、仅索引侧 NFC
    │   │   └── tauriBridge.ts               # invoke 封装与 Vitest/无头预览回退适配器
    │   ├── store/
    │   │   └── workbenchStore.ts            # Zustand 状态（OS 深浅色/地区纸张/多标签/弹窗/4 区焦点/IPC 事件）
    │   ├── components/
    │   │   ├── BrandIcons.tsx               # 官方 logo-mono.svg 与 logo-mark.svg（rfMark-* ID 隔离）
    │   │   ├── AppShell.tsx                 # data-rf-theme 根容器与全局快捷键调度器（F6/Esc/F5/B/W）
    │   │   ├── TopTitlebar.tsx              # 40px 顶栏、原生菜单、aria-live MCP 胶囊、主题与语种切换
    │   │   ├── ContextToolbar.tsx           # 按 Doc/Sheet/Deck 切换单行工具栏与 fx 公式栏
    │   │   ├── StartCenter.tsx              # 三格式新建卡片、最近卷宗、MCP Bridge 一键注册卡片
    │   │   ├── SidebarPane.tsx              # 240px 文件树 / 大纲 / 列 Schema
    │   │   ├── MainStage.tsx                # 36px tablist + 审阅横幅 + 三格式骨架视图
    │   │   ├── InspectorPane.tsx            # 288px Inspector | Review | Comments 三标签
    │   │   ├── StatusBar.tsx                # 28px tabular-nums 指标栏
    │   │   └── modals/
    │   │       ├── ModalDialogFrame.tsx     # WAI-ARIA role=dialog + Tab/Shift+Tab 焦点陷阱公共外框
    │   │       ├── DiffReviewModal.tsx      # ChangeSet 安全审计摘要与大表结构化 Diff
    │   │       └── SoftGatePreviewModals.tsx # 统一打印预览 / Brand Kit Soft Gate / F5 全屏放映
    │   └── __tests__/
    │       └── workbench.test.tsx           # 词典/藏文/品牌 SVG/OS 跟随/焦点陷阱/F6/WCAG 2.1.4/逻辑属性门禁
    └── src-tauri/                           # 独立 Cargo [workspace]（专属 Cargo.lock）
        ├── Cargo.toml                       # path deps -> ../../../crates/raben-{core,ipc}
        ├── Cargo.lock                       # 独立锁文件（纳入 Git）
        ├── build.rs                         # 嵌入 RABEN_BUILD_RELEASED_AT、dist 兜底与 externalBin sidecar 准备
        ├── tauri.conf.json                  # dev.rabenfolio.RabenFolio、CSP、externalBin、icon 路径
        ├── capabilities/default.json        # main 窗口最小权限
        ├── src/
        │   ├── lib.rs                       # 模块导出与 Tauri Builder 装配
        │   ├── main.rs                      # 二进制入口
        │   ├── providers.rs                 # ThemeProvider/BrandProvider/DeliveryHook 与 tokens.json 8 主题校准
        │   ├── license.rs                   # Ed25519 BTreeMap 确定性验签、双公钥轮换与 UTC 秒级过期拦截
        │   ├── mcp_bridge.rs                # 5 种安装渠道探测与持久路径（Windows Roaming/Local 分离）
        │   ├── state.rs                     # DesktopSessionManager（Workspace + 崩溃恢复 + IpcServer）
        │   └── commands.rs                  # 8 个初始 Tauri command 句柄
        └── tests/
            └── desktop_skeleton_contract.rs # Providers(8 主题)/License(UTC)/MCP(Windows+AppImage)/IPC+Diff 测试
```

### 3.2 跨 Workspace 开源衔接边界矩阵（严守 `ADR-0001` / `ADR-0011`）

以下 4 项能力在封版契约中明确归属开源 `crates/*`，已在 `v1.1` 中显式拆为独立子任务，**禁止**下沉至闭源 `apps/desktop/` 或让 `raben-core` 反向依赖桌面端：

| 衔接子任务 | 归属开源 crate | 缺口与必须补齐的契约行为 | 契约依据 |
|---|---|---|---|
| **`P2-T2a`** | `crates/raben-ipc` + `crates/raben-cli` | 补齐 Windows Named Pipe `\\.\pipe\raben-<sid>-<ws_hash12>`（当前用户 SID DACL）与 `%LOCALAPPDATA%\RabenFolio\run\<ws_hash12>.json`；新增 `raben open [path]` 发送 `workspace.focus_file`；为 `raben snapshot restore` 补齐 `--cascade-recalc` 与 `file.external_changed` 通知 | [契约 02 §4.1–§4.2](./contracts/02-mcp-changeset-ipc-contract.md)、[主规格书 §8.1](./architecture.md#81-cli-命令设计单二进制-raben)、[契约 01 §5](./contracts/01-storage-and-formula-contract.md) |
| **`P2-T3a`** | `crates/raben-core/src/changeset/diff.rs` | `file_count` 按目标路径去重、扫描 `md_section_patch.patch_content`；大表 `LargeTableDiff` 补齐 Polars 列类型 Δ、配对 `.meta.json` Sidecar 公式/格式 Δ、数值列 `SUM` / `AVG` / 空值率 Δ；`blob_output` 输出 `provenance` 与源码视图元数据 | [契约 02 §6](./contracts/02-mcp-changeset-ipc-contract.md) |
| **`P2-T5a`** | `crates/raben-core/src/sheet_csv/` | 在内核落地 `SheetEditOverlay`（`LogicalRowMap` O(log N) 行增删、`<= 100,000` 脏格稀疏 `HashMap` 与 `> 100,000` 自动提升 `ColumnTransformLayer`、`proptest` 撤销/重做可逆性、脏编辑物化合并至 `csv_query_sql`“所见即所查”、快照优先流式原子写回保留编码/BOM/`line_ending`）及 ICU4X `collation = "bo"` 基字排序 | [主规格书 §5.3](./architecture.md#53-csv-引擎百万行编辑excel-公式引擎与-sidecar-元数据sheet-csv)、[契约 01 §6.4](./contracts/01-storage-and-formula-contract.md)、[ADR-0012](./adr.md#adr-0012) |
| **`P2-T8a`** | `crates/raben-core/src/pipeline/` | 将 `ThemeProvider` / `BrandProvider` / `DeliveryHook` 接入 `delivery.rs` 与 `typst_pdf.rs`（提供带 provider 参数入口并保留 `&NoopProvider` 兼容包装），补齐 4 款正式封面模板、双版 Logo、主色变量覆写、法务页脚与斜纹水印的纯排版原语（零 License 判断） | [ADR-0011](./adr.md#adr-0011)、[design-system.md §4.2](./design-system.md#accessibility-invariants) |

### 3.3 进程间通信与权限边界矩阵

| 通道 | 传输机制 | 承载数据 | 安全边界 |
|---|---|---|---|
| **命令控制通道** | Tauri `invoke`（JSON） | 打开工作区、Bootstrap、ChangeSet Diff、License 评估、MCP 注册计划、Brand 主色校准 | 仅 `main` 窗口授权；所有路径校验委托 `raben-core` `Workspace` 沙箱 |
| **大表视口通道** | `tauri::ipc::Response::new(bytes)` 或自定义 `raben-tile://` URI Scheme（`P2-T5b`，吸收 `ADR-0008` Spike S2 修正） | 字典编码 + 空值位图紧凑列式 `64×32` 瓦片帧（或 Arrow IPC）+ 方向 `±2` 屏预取 | 规避 `WKWebView` `Channel` `Array` 装箱，确保真零拷贝 `ArrayBuffer` |
| **CLI/MCP 实时事件桥** | `raben-ipc`（Unix `0700` Socket / Windows SID DACL Named Pipe） | `changeset.{created,updated,resolved,recovered}`、`file.external_changed`、`workspace.focus_file` | 首帧 32B CSPRNG Token + `1 s` 超时 + `O_NOFOLLOW`，绝不落盘工作区 |
| **HTML 预览隔离通道** | `<iframe sandbox="allow-scripts">` + `postMessage` | Deck 渲染预览与 `Click-to-Inspect` `data-raben-block` 选中事件 | 无 Tauri `invoke` 权限、严格 CSP、白名单 `event.source` 与消息 Schema |

---

## 4. Phase 2.0 详细实施方案（12 周 WBS · `P2-T0` ~ `P2-T10`）

### Task P2-T0（前置/并行）：Phase 0 Track B 跨平台物理真机与藏文母语签收

**Files:**
- Modify: `spikes/s2-report.md`, `spikes/s3-report.md`, [`docs/adr.md`](./adr.md), [`docs/release-readiness.md`](./release-readiness.md)

- [ ] **Step 1**：在 Windows 11 `WebView2` 与 Ubuntu 24.04 `WebKitGTK 4.1` 物理机采集 10 s 滚动帧时间（`p95 <= 16.7 ms` / `<= 25 ms`，单瓦片 RTT `<= 4 ms`）、VoiceOver/NVDA 读屏核对及藏文 IME 组合输入截图，回填 `spikes/s2-report.md`。
- [x] **Step 2**：复核三平台样例报告 PDF 页数与版式一致性（`rust-ci` Run `52067658538` 全部 `1 page / 26,120 B`、Linux PDF 视觉回归 `<= 0.5%` PASS、macOS + Windows 11 `PC-DOULABEN` 交互式 CJK + 藏文目视核验通过），已回填 `spikes/s3-report.md`。
- [x] **Step 3**：已完成 `Jomolhari-Regular.ttf` vs `Noto Serif Tibetan` `180 DPI` 样张对比评审并正式选定 **`Jomolhari-Regular.ttf`**（2026-12-27）；`ADR-0004` 与 `ADR-0012` 现均为 `Accepted`（`ADR-0008` 仍待 `P2-T0 Step 1` 的 Win11 `WebView2` / Ubuntu `WebKitGTK` 滚帧与读屏签收）。

---

### Task P2-T1（第 1–2 周）：独立 Tauri v2 Workspace 与桌面审阅器骨架（已完成并加固）

**Files:**
- Modify: `.gitignore`（追加 `apps/desktop/src-tauri/{target,gen,binaries}/`，保留 `Cargo.lock` 跟踪）
- Create/Update: `apps/desktop/src-tauri/{Cargo.toml, build.rs, tauri.conf.json, capabilities/default.json}`
- Create/Update: `apps/desktop/src-tauri/src/{lib.rs, main.rs, providers.rs, license.rs, mcp_bridge.rs, state.rs, commands.rs}`
- Create/Update: `apps/desktop/src-tauri/tests/desktop_skeleton_contract.rs`
- Create/Update: `apps/desktop/{package.json, tsconfig.json, vite.config.ts, index.html, README.md}`
- Create/Update: `apps/desktop/src/{vite-env.d.ts, main.tsx, App.tsx, styles/app.css, lib/tibetan.ts, lib/tauriBridge.ts, store/workbenchStore.ts}`
- Create/Update: `apps/desktop/src/i18n/{index.ts, locales/en.json, locales/zh-CN.json, locales/es.json}`
- Create/Update: `apps/desktop/src/components/{BrandIcons.tsx, AppShell.tsx, TopTitlebar.tsx, ContextToolbar.tsx, StartCenter.tsx, SidebarPane.tsx, MainStage.tsx, InspectorPane.tsx, StatusBar.tsx}`
- Create/Update: `apps/desktop/src/components/modals/{ModalDialogFrame.tsx, DiffReviewModal.tsx, SoftGatePreviewModals.tsx}`
- Create/Update: `apps/desktop/src/__tests__/workbench.test.tsx`

- [x] **Step 1**：搭建独立 `apps/desktop/src-tauri/` Workspace，声明 `bundle.externalBin: ["binaries/raben"]` 与 `default = ["desktop-updater"]`（Flatpak `--no-default-features` 禁更新器），实现 `providers.rs` 读取 `tokens.json` 全 8 主题真实表面与 `accentSoft` alpha 校准、`license.rs` 显式 `BTreeMap` 确定性 Ed25519 验签与 UTC `(epoch_secs, nanos)` 解析、`mcp_bridge.rs` 区分 Windows `%APPDATA%\Claude`（Roaming）与 `%LOCALAPPDATA%\Programs\RabenFolio\raben.exe`。
- [x] **Step 2**：搭建 React 19 + Tailwind v4 + Zustand + 官方 `logo-mono.svg`/`logo-mark.svg`（`rfMark-*` ID 隔离）+ OS `prefers-color-scheme` 与地区默认纸张（`A4`/`Letter`）跟随 + 3 语词典 + Start Center + 三栏骨架 + `ModalDialogFrame` `Tab`/`Shift+Tab` 焦点陷阱与 Vitest 静态规范测试。
- [x] **Step 3**：通过全部门禁：`cargo fmt/clippy/test` + `--no-default-features`（`apps/desktop/src-tauri/`）、`npm --prefix apps/desktop run typecheck && test && build`、根 Workspace 零污染、三道文档门禁与 `verify_open_core_export.sh`。

---

### Task P2-T2（第 3 周）：`P2-T2a` 跨平台 IPC 补齐 + Start Center、信任授权弹窗与草稿恢复

**Files:**
- Modify（`P2-T2a` 开源衔接）: `crates/raben-ipc/src/lib.rs`, `crates/raben-cli/src/{main.rs, commands/mod.rs}`
- Modify: `apps/desktop/src-tauri/src/{mcp_bridge.rs, state.rs, commands.rs}`
- Create: `apps/desktop/src-tauri/src/recovery.rs`
- Create: `apps/desktop/src/components/{RecoveryBanner.tsx, TrustPromptDialog.tsx}`
- Test: `crates/raben-ipc/tests/ipc_bridge.rs`, `apps/desktop/src-tauri/tests/mcp_install_and_recovery.rs`

- [x] **Step 1（`P2-T2a`）**：在 `raben-ipc` 实现 `#[cfg(windows)]` Named Pipe `\\.\pipe\raben-<sid>-<ws_hash12>`（SID DACL + `%LOCALAPPDATA%\RabenFolio\run\<ws_hash12>.json`）；在 `raben-cli` 新增 `raben open [path]` 发送 `workspace.focus_file`，为 `raben snapshot restore` 补齐 `--cascade-recalc` 与 `file.external_changed` 推送。
- [x] **Step 2**：实现随包 `raben` CLI 原子安装/版本同步（macOS 校验 Hardened Runtime 签名并软链 `~/.local/bin/raben`；Linux `.AppImage` 拷入 `~/.local/bin/raben` 禁写 `/tmp/.mount_*`；Flatpak 写 `flatpak run --command=raben`；Windows 写 `%LOCALAPPDATA%\Programs\RabenFolio\raben.exe`）与宿主配置写入前 `.bak` 备份。
- [x] **Step 3**：将 `IpcServer` 事件泵接通至 Tauri `app.emit("raben://ipc-event", ...)`，并落地 4 项工作区安全提示：**Workspace Trust / 外部 `[mounts]` 授权弹窗**（[`契约 01 §1.2–§1.3`](./contracts/01-storage-and-formula-contract.md)）、**SMB/NFS 并发降级提示条**（[`契约 02 §5`](./contracts/02-mcp-changeset-ipc-contract.md)）、**`version > SELF` 高版本 Schema 只读提示条**（[`契约 04 §4`](./contracts/04-engineering-and-release-contract.md)）及 **孤儿 Sidecar 一键重连提示条**（[`契约 01 §2.4`](./contracts/01-storage-and-formula-contract.md)）。
- [x] **Step 4**：实现 `.raben/recovery/<hash>.draft`（Doc/Deck 空闲 `3 s` 去抖）与 `.journal.jsonl`（Sheet 事务追加）读写、保存/关闭清理及重启恢复提示条。

---

### Task P2-T3（第 4–5 周）：`P2-T3a` 完整大表 Diff 内核 + ChangeSet 可视化审阅器

**Files:**
- Modify（`P2-T3a` 开源衔接）: `crates/raben-core/src/changeset/diff.rs`
- Create: `apps/desktop/src/components/modals/{LargeTableDiffView.tsx, PreviewSanitizedFrame.tsx}`
- Modify: `apps/desktop/src/components/modals/DiffReviewModal.tsx`, `apps/desktop/src-tauri/src/commands.rs`
- Test: `crates/raben-core/tests/changeset_crash_recovery.rs`, `apps/desktop/src/__tests__/diffReview.test.tsx`

- [x] **Step 1（`P2-T3a`）**：修复 `build_diff_view` 去重 `file_count` 并扫描 `md_section_patch.patch_content`；对 `> 1,000` 行或 `> 2 MiB` CSV 的 `LargeTableDiff` 补齐 Polars 列类型 Δ、配对 `.meta.json` Sidecar 公式/格式 Δ 与数值列 `SUM` / `AVG` / 空值率 Δ。
- [x] **Step 2**：在弹窗顶部置顶安全审计摘要栏（去重文件数、`(CSV, .meta.json)` 原子对状态、新增外链/主动脚本数、零宽/双向控制符高亮数），`blob_output` 同时提供 `provenance` 溯源链与源码视图 tab。
- [x] **Step 3**：接入按文件拆单 `split` 与下游跨表过期阻断告警（`ERR_CHANGESET_DEPENDENT_STALE`）；暂存 HTML 预览复用净化后的 `PreviewSanitizedFrame`（无条件剥离脚本）。
- [x] **Step 4**：接入桌面端 `Accept` / `Reject` / `Rebase` 命令，在桌面存在未保存 `SheetEditOverlay` 编辑时强制弹窗提示冲突并禁止静默覆盖。

---

### Task P2-T4（第 5–6 周）：Doc（`.md`）CodeMirror 6、离屏 Mermaid/KaTeX、`Page Setup` 与 `data-raben-cite` 跳源

**Files:**
- Create: `apps/desktop/src/components/doc/{DocEditor.tsx, DocPreviewPane.tsx, CitationJumpHandler.ts, MermaidOfflineRenderer.ts, PageSetupPanel.tsx}`
- Modify: `apps/desktop/src/components/{SidebarPane.tsx, MainStage.tsx, InspectorPane.tsx}`
- Test: `apps/desktop/src/__tests__/docEditor.test.tsx`

- [x] **Step 1**：集成 `CodeMirror 6` Markdown 源码编辑（保留原始字节换行符 `lf`/`crlf` 与原始藏文 Unicode 序列，**零 NFC 正文改写**，字素簇光标与 IME 组合输入保护）、`Cmd/Ctrl + K` 插入链接、`Cmd/Ctrl + S` 保存与拖拽/粘贴本地图片归档至同级 `assets/`。
- [x] **Step 2**：接入内置 WebView 离屏 **Mermaid → 静态矢量 SVG** 预渲染与离线随包 **KaTeX CSS/WOFF2**（零外链 CDN，[`契约 03 §1.1`](./contracts/03-pipeline-i18n-shipping-contract.md)）。
- [x] **Step 3**：实现 `Flow` / `Page A4` 双视图（暗色主题纸面图表与语义涨跌表格局部注入 `data-rf-theme="lapis-sand"`）及右侧 Inspector **`Page Setup` 可视化面板**（纸张/方向/边距/分栏/封面/目录/页眉页脚）。
- [x] **Step 4**：解析 `data-raben-cite="<path>#<digest>@sha256:<sha12>"` 点击事件，一键切换至目标 Sheet 标签并高亮对应单元格/查询区域。

---

### Task P2-T5（第 7–8 周）：`P2-T5a` 内核 `SheetEditOverlay` & 藏文排序 + `P2-T5b` 零拷贝虚拟网格与公式栏

**Files:**
- Create（`P2-T5a` 开源衔接）: `crates/raben-core/src/sheet_csv/{edit_overlay.rs, collation.rs}`
- Modify（`P2-T5a` 开源衔接）: `crates/raben-core/src/sheet_csv/{mod.rs, engine.rs}`
- Create（`P2-T5b` 桌面壳）: `apps/desktop/src-tauri/src/sheet_tiles.rs`
- Create（`P2-T5b` 前端）: `apps/desktop/src/components/sheet/{CanvasGrid.tsx, AriaGridMirror.tsx, FormulaBar.tsx, DriftBanner.tsx, tileCodec.ts}`
- Test: `crates/raben-core/tests/sheet_edit_overlay.rs`, `apps/desktop/src-tauri/tests/sheet_tiles_contract.rs`, `apps/desktop/src/__tests__/sheetGrid.test.tsx`

- [x] **Step 1（`P2-T5a`）**：在 `raben-core` 实现 `SheetEditOverlay`（`LogicalRowMap` O(log N) 行增删、`<= 100,000` 脏格稀疏 `HashMap` 与 `> 100,000` 自动提升 `ColumnTransformLayer`、撤销/重做 `proptest` 可逆性测试、脏编辑合并进 `csv_query_sql`“所见即所查”、先快照后分块流式原子写回保留编码/BOM/`line_ending`）及 ICU4X `collation = "bo"` 基字排序。
- [x] **Step 2（`P2-T5b` · 吸收 `ADR-0008` Spike S2 修正）**：采用 **`tauri::ipc::Response::new(bytes)` 或自定义 `raben-tile://` URI Scheme** 传输真零拷贝 `ArrayBuffer`（替代 `WKWebView` 下发生 `Array` 装箱的 `Channel<InvokeResponseBody::Raw>`），并使用**字典编码 + 空值位图紧凑列式帧（或 Arrow IPC）**替代固定 `8 B/格` 索引表；叠加前端 LRU 缓存与视觉隐藏 ARIA `role="grid"` 镜像。
- [x] **Step 3（`P2-T5b`）**：实现藏文行高自适应（`>= 32px`，默认 `26px`）、公式栏（`fx`）、选区 `SUM / AVG / COUNT / MIN / MAX` 实时聚合、工具栏 `Export .xlsx`、`Data → Recalculate Now`（显式刷新冻结的 `TODAY()/NOW()`）及外部 CSV 篡改**三选一漂移处理条**。

---

### Task P2-T6（第 9 周）：Deck（`.html`）沙箱分屏、6 预设版式、命令面板与 `F5` 放映

**Files:**
- Create: `apps/desktop/src/components/deck/{DeckSplitEditor.tsx, DeckSandboxFrame.tsx, PresentationOverlay.tsx}`
- Create: `apps/desktop/src/components/modals/CommandPaletteModal.tsx`
- Test: `apps/desktop/src/__tests__/deckSandbox.test.tsx`

- [x] **Step 1**：实现 `CodeMirror 6` 分屏源码 + 隔离 `<iframe sandbox="allow-scripts">` 实时预览（无 Tauri `invoke` 权限 + 严格 CSP）及受白名单校验的 `postMessage` `Click-to-Inspect`。
- [x] **Step 2**：内置 **6 种商务预设版式（`data-raben-layout`：`cover` / `two-column` / `media-split` / `kpi-grid` / `chart-focus` / `closing`）**（[`契约 03 §3.3`](./contracts/03-pipeline-i18n-shipping-contract.md)）。
- [x] **Step 3**：补齐全局 **Command Palette（`Cmd/Ctrl + Shift + P`）** 与 [`契约 03 §3.2`](./contracts/03-pipeline-i18n-shipping-contract.md) 全部 Phase 2.0 快捷键（`Cmd/Ctrl + S`、`Cmd/Ctrl + Z / Shift+Z / Y`、`Shift + F5` 从当前页放映）；放映覆盖层支持 **`B / W / G / L`**（`S` 在 Phase 2.0 复用 Phase 1.5 单窗备注叠层，独立双屏原生窗口统一归 Phase 2.1+）。
- [ ] **Step 4（可选 `deck_render_preview` 跨层规范）**：若启用第 17 个只读工具，Doc/Sheet 由 `raben-core` `typst-svg` 纯 Rust 渲染，Deck `.html` 仅经 `raben-ipc` 委托已运行的桌面隔离 WebView（或回退净化后 Chromium），严禁 `raben-mcp` 反向依赖闭源桌面端。

---

### Task P2-T7（第 10 周）：三格式统一打印预览（`Cmd/Ctrl + P`）

**Files:**
- Create: `apps/desktop/src/components/modals/UnifiedPrintModal.tsx`
- Modify: `apps/desktop/src-tauri/src/commands.rs`（接入 `raben_core::pipeline::typst_pdf` 与 `deck_html_to_pdf_sandboxed`）
- Test: `apps/desktop/src/__tests__/printPreview.test.tsx`

- [x] **Step 1**：实现左画布真实比例阴影纸张预览（`50%~200%` 缩放、单页 / 双页对开、页码跳转）与右控制栏（目标输出、纸张 `A4/Letter/...`、方向、边距、页眉页脚、页码范围）。
- [x] **Step 2**：Doc/Sheet 直连内嵌 `Typst` 输出（预览即产物，三平台一致）；Sheet 启用横向一页宽、重复表头与 **大表防误打护栏**（`> 2,000` 行或预计 `> 50` 页拦截提示）。
- [x] **Step 3**：Deck 启用整页 / 讲义拼版（2/4/6 页）与 `Ink-Saver` 省墨浅色打印（暗色主题图表自动重映射 `lapis-sand`）。

---

### Task P2-T8（第 11 周）：`P2-T8a` 内核 Provider 管线接线 + Pro Brand Kit 与更新过期护栏

**Files:**
- Modify（`P2-T8a` 开源衔接）: `crates/raben-core/src/pipeline/{delivery.rs, typst_pdf.rs}`
- Create: `apps/desktop/src/components/modals/BrandKitModal.tsx`, `apps/desktop/src/themes/README.md`
- Create: `apps/desktop/src-tauri/src/updater_guard.rs`
- Modify: `apps/desktop/src-tauri/src/{providers.rs, license.rs, commands.rs}`
- Test: `crates/raben-core/tests/pipeline_phase15.rs`, `apps/desktop/src-tauri/tests/brand_and_license.rs`

- [x] **Step 1（`P2-T8a`）**：在 `raben-core::pipeline` 新增消费 `&dyn ThemeProvider`、`&dyn BrandProvider`、`&dyn DeliveryHook` 的入口函数（旧入口保持 `&NoopProvider` 封装），并实现 **4 款正式封面模板**、双版 Logo、校准后色板覆写、法务页脚与斜纹水印排版原语（零 License 判断）。
- [x] **Step 2**：落地应用数据目录多品牌档案存储（不污染工作区 Git）与闭源 Pro 主题扩展目录 `apps/desktop/src/themes/<id>/`（`tokens.css` + `templates/*.html`），完成 Free 实时预览 + 导出温和引导的 Soft Gate。
- [x] **Step 3**：对接 Tauri Updater（非 Flatpak 构建）：读取更新清单 `released_at` 与本机 `updates_until` 按 UTC 秒级比对，过更新期一律 `WarnManualConfirmRequired` 并链接可永久回退的历史签名包。

---

### Task P2-T9（第 11–12 周）：3 语国际化验收、藏文 E2E、`axe-core` 无障碍与本地脱敏诊断包

**Files:**
- Modify: `apps/desktop/src/i18n/locales/{en,zh-CN,es}.json`
- Create: `apps/desktop/src-tauri/src/diagnostics.rs`（输出本地脱敏 zip，导出前预览并支持逐项剔除）
- Test: `apps/desktop/src/__tests__/a11yAndI18n.test.tsx`

- [x] **Step 1**：提交 `package-lock.json`（标准化 `npm ci`）并启用 `locales/*.json` Key 完整性校验、`stylelint-use-logical` 与 `RabenFolio` 命名不变式检查。
- [x] **Step 2**：`axe-core` 自动无障碍扫描、Typst Doc/Sheet PDF → PNG 视觉回归（`scripts/verify_pdf_visual_regression.py`，阈值 **`0.5%`**，[`契约 04 §3`](./contracts/04-engineering-and-release-contract.md)）及 Playwright `200%` 缩放（`640×400`）/ `prefers-reduced-motion` / `forced-colors` 回归均已落地并通过验证。
- [x] **Step 3**：验证“帮助 → 导出诊断包”零文档正文泄露、零静默网络上报。

---

### Task P2-T10（第 12 周）：PR 级 `desktop-ci.yml`、三平台签名发布 CI 与 `tauri-driver` E2E

**Files:**
- Create: `.github/workflows/desktop-ci.yml`（每个 PR 触发，固定 GitHub Actions commit SHA）
- Create: `.github/workflows/desktop-release.yml`（打 Tag 触发，固定 GitHub Actions commit SHA）
- Create: `apps/desktop/e2e/smoke.spec.ts`

- [ ] **Step 1（PR 级 CI）**：`.github/workflows/desktop-ci.yml` + `rust-ci.yml` + `design-gates.yml` + `open-core-mirror.yml` 已全绿通过（`package-lock.json` + `npm ci`、Playwright Chromium E2E、PDF 视觉回归、Node 24 Action SHA）；`cargo-vet` 审计待按需初始化。
- [ ] **Step 2（发布矩阵）**：`.github/workflows/desktop-release.yml` 已接入真实 CycloneDX 1.5 SBOM 生成（`scripts/generate_cyclonedx_sbom.py`）、体积与 SHA-256 门禁（`scripts/verify_release_artifacts.py`，CLI `<= 55 MB` / 桌面壳 `<= 32 MB`）、`RABEN_BUILD_RELEASED_AT`、`RABEN_REQUIRE_REAL_SIDECAR=1` 与 Sigstore provenance；三平台签名/公证证书（Apple Developer ID / Windows Authenticode / Flatpak）与首次 `desktop-v*` 打标发布待外部配置。
- [ ] **Step 3**：Playwright E2E 冒烟测试（`apps/desktop/e2e/smoke.spec.ts`，覆盖 Start Center 主题/语种、`data-raben-cite` 跳源、ChangeSet 大表 Diff 审阅、Deck `F5`/`G`/`L`/`B`/`Esc` 放映、Diagnostics 脱敏导出与打印预览）已实现并接入 `.github/workflows/desktop-ci.yml`；原生 `tauri-driver` WebView E2E 与 `beta` 通道 72 小时观察待发布前完成。

---

## 5. Phase 2.1+ 与 Phase 2.5 衔接边界（明确不含在 Phase 2.0）

| 延后阶段 | 延后能力 | 预留接口 |
|---|---|---|
| **Phase 2.1+** | TipTap 可视编辑、W3C `TextQuoteSelector` 批注编辑 UI、Sheet 冻结/筛选/条件格式/40+ 函数、Slide Sorter 拖拽排序与**独立双屏 `S` 演讲者原生窗口**、纯 Rust `.docx ↔ .md`、其余 7 种界面语言（`zh-TW`/`ja`/`ko`/`fr`/`de`/`pt`/`ru`）、Linux `arm64` 桌面安装包、Pro 批量 `$param` 交付流水线与透视表 | `MainStage` 编辑器插槽、`raben-core` `compat_io`、`i18n` JSON 词典、`BrandProvider` |
| **Phase 2.5** | 内置 BYOK / 本地 Ollama / ACP 外部托管 Agent AI 侧栏 | 右侧 `InspectorPane` 标签扩展 + `raben-core` `ToolRegistry` + `ChangeSet` |
