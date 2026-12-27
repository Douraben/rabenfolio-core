# RabenFolio 设计与架构文档导航（Documentation Hub）

> **当前封版基线**：`Architecture & Contracts v1.0` · `Theme Tokens v1.4.1（8 主题 × 64 项 = 512 项门禁）` · `Desktop UI Blueprint v1.5`  
> **定位**：面向 AI Agent 时代的本地文档/数据审阅与交付工作台（`Doc .md` + `Sheet .csv` + `Deck .html`）+ 开源 Headless Rust Office MCP 引擎（`raben`）。

---

## 1. 文档全景矩阵（按职责单一事实源划分）

| 文档 | 核心内容与职责边界 | 适用对象 |
|---|---|---|
| **[`architecture.md`](./architecture.md)** | **产品与架构设计主规格书（v1.0）**：产品目标与反目标、方案选型、Open-Core 双 Cargo Workspace 拓扑、三格式核心数据模型与统一打印系统、ChangeSet 链式暂存协议、CLI & 16 个 MCP 工具总览、商业化路线图、2026–2028 前瞻预留及 **§13 Phase 0 技术 Spike 计划** | 全体成员 / 架构师 / 开源贡献者 |
| **[`contracts/01-storage-and-formula-contract.md`](./contracts/01-storage-and-formula-contract.md)** | **契约 01（存储与公式）**：`.raben/workspace.toml`、Workspace Trust 与受保护控制路径黑名单、受信任只读 `[mounts]`、Zero-PII 脱敏画像、Sidecar 镜像与 W3C `TextQuoteSelector` 批注、11 语言 CSV 编码/千分位嗅探、`.xlsx` 多表互转与外链/DDE 公式隔离、BLAKE3 快照原子配对、A1 公式精度/跨表级联/易失冻结 | `raben-core` 存储、CSV 与公式实现 |
| **[`contracts/02-mcp-changeset-ipc-contract.md`](./contracts/02-mcp-changeset-ipc-contract.md)** | **契约 02（MCP / ChangeSet / IPC）**：ChangeSet 状态机与四阶段 `commit.journal`、Staged Overlay 物化缓存、16 个 MCP Tools + 2 个静态资源 + 3 个动态资源模板、`raben --schema` 同源 `ToolRegistry`、SQL AST 白名单与 `$param` 绑定、**27 个错误码 + 7 个警告码**、外置 `raben-ipc` 协议、大表结构化 Diff | `raben-mcp`、`raben-cli`、`raben-ipc` 实现 |
| **[`contracts/03-pipeline-i18n-shipping-contract.md`](./contracts/03-pipeline-i18n-shipping-contract.md)** | **契约 03（管线 / 国际化 / 桌面分发）**：按需离线内联、纯 Rust `raben-view` SVG 图表与 LF 归一化 `data-raben-cite` 血缘、暗色纸面 `lapis-sand` 重映射、`TypstWorld` 沙箱与 Chromium 预净化断网、`--reproducible` 确定性构建、11 语言与藏文（`bo`）一等排版硬护栏、桌面前端栈与快捷键、Ed25519 离线 Soft Gate 与三平台随包 CLI 注册 | 交付管线、i18n/藏文排版、Tauri 桌面打包 |
| **[`contracts/04-engineering-and-release-contract.md`](./contracts/04-engineering-and-release-contract.md)** | **契约 04（工程化 / 测试 / 供应链）**：Rust 工具链与 Linux `musl` `mimalloc`、双 Cargo Workspace 与方案 1 `assets/branding/` 源码仓只读镜像 + `crates.io` 剔除、CI/CD 矩阵、10 层测试策略、Schema 向前兼容规则、KMS 密钥轮换与零遥测诊断包 | CI/CD、安全测试与版本发布 |
| **[`design-system.md`](./design-system.md)** | **视觉与桌面设计系统规范**：曜石折纸渡鸦品牌色彩隔离边界、8 套官方主题语义 Token（v1.4.1，含 `--rf-paper-*` 纸面 SSOT 与强调色三件套）、桌面端三栏骨架与五大弹窗规范（v1.5）、桌面无障碍不变式（WAI-ARIA / 键盘焦点环 / Canvas `grid` 镜像） | 前端 UI 组件库、主题与导出模板开发 |
| **[`adr.md`](./adr.md)** | **架构决策记录总集（ADR-0001 ~ ADR-0012）**：12 项关键技术与产品分层决策的背景、备选对比、量化验收指标与固定锚点（`#adr-0001` ~ `#adr-0012`） | 架构评审与 Phase 0 Spike 结论回写 |
| **[`implementation-plan.md`](./implementation-plan.md)** | **开发实施方案（Phase 0 + Phase 1）**：`spikes/` 与双 Cargo Workspace 目标目录、Phase 0 S1–S4 逐项执行手册（`P0-T0`–`P0-T5`）、Phase 1 开源 MCP 引擎逐周 WBS（`P1-T1`–`P1-T9`）、高危失效测试绑定与 Phase 1.5/2.0 衔接接口 | 研发实施 / AI Coding Agent / 里程碑验收 |
| **[`release-readiness.md`](./release-readiness.md)** | **Phase 1 / 1.5 发布就绪清单**：三平台导出一致性验证结果、开源镜像白名单与发布密钥检查单、MCP Registry 上架检查单及 Phase 0 Track B 待签收项 | 发布验收 / 开源镜像 / MCP Registry |
| **[`CHANGELOG.md`](./CHANGELOG.md)** | **架构与设计系统演进日志**：`v0.5 → v1.0` 历轮设计审查收口记录，以及主题设计系统 `v1.0 → v1.4.1` 历次保色相明度调色归档 | 历史溯源 |

---

## 2. 离线可交互视觉原型（零运行时外链 CDN）

| 原型文件 | 用途与覆盖场景 |
|---|---|
| **[`prototypes/architecture-diagram.html`](./prototypes/architecture-diagram.html)** | **交互式全景架构图（v1.0）**：支持 8 套官方主题实时切换、全系统拓扑节点点击下钻、核心安全沙箱与 2026–2028 前瞻扩展速览 |
| **[`prototypes/desktop-ui-preview.html`](./prototypes/desktop-ui-preview.html)** | **桌面端高保真 UI 交互原型（v1.5）**：完整演示 Start Center（一键 MCP 宿主注册）、Doc（A4 纸面/`data-raben-cite` 血缘跳源）、Sheet（百万行网格/公式栏/外部漂移处理条）、Deck（分屏源码/Click-to-Inspect/`F5` 全屏放映/`S` 双屏演讲者暗色控台）、MCP Diff 审阅弹窗、Brand Kit Pro 软门禁与统一打印预览 |

> 原型依赖的离线样式引擎存放于 [`vendor/`](./vendor/README.md)；原型内嵌的 8 套主题 CSS 变量由 [`scripts/build_tokens.py`](../scripts/build_tokens.py) 从 [`assets/themes/tokens.json`](../assets/themes/tokens.json) 自动同步。

---

## 3. 按角色推荐阅读路径

- **首次了解项目（10 分钟）**：根 [`README.md`](../README.md) → [`architecture.md`](./architecture.md)（§1–§4、§10）→ 浏览器打开 [`prototypes/desktop-ui-preview.html`](./prototypes/desktop-ui-preview.html) 与 [`prototypes/architecture-diagram.html`](./prototypes/architecture-diagram.html)。
- **启动 Phase 0 技术 Spike 与 Phase 1 研发**：[`implementation-plan.md`](./implementation-plan.md)（逐任务执行手册与门禁断言）→ [`architecture.md#phase-0-spike`](./architecture.md#phase-0-spike)（§13 S1–S4 任务表）→ [`adr.md`](./adr.md)（重点核对标 🧪 的 ADR-0003 / 0004 / 0005 / 0008 验收阈值）。
- **编码 Agent / 模块开发者按需加载（最小上下文开销，工作区全局规则见根 [`AGENTS.md`](../AGENTS.md) 与 [`GEMINI.md`](../GEMINI.md)）**：
  - 开发 **`workspace / sheet_csv / formula / snapshot`** → 仅加载 [`contracts/01`](./contracts/01-storage-and-formula-contract.md) + [`adr.md#adr-0002`](./adr.md#adr-0002) / [`#adr-0005`](./adr.md#adr-0005)；
  - 开发 **`changeset / raben-mcp / raben-cli / raben-ipc`** → 仅加载 [`contracts/02`](./contracts/02-mcp-changeset-ipc-contract.md) + [`adr.md#adr-0006`](./adr.md#adr-0006) / [`#adr-0010`](./adr.md#adr-0010)；
  - 开发 **`pipeline / Typst PDF / 藏文排版 / Tauri 壳`** → 仅加载 [`contracts/03`](./contracts/03-pipeline-i18n-shipping-contract.md) + [`design-system.md`](./design-system.md)；
  - 配置 **CI / 开源镜像 / 签名发布** → 仅加载 [`contracts/04`](./contracts/04-engineering-and-release-contract.md) + [`../NOTICE`](../NOTICE)。

---

## 4. 设计与文档自动化 CI 门禁

修改 `assets/`、`docs/` 或 `README.md` 后，可本地一键运行与 GitHub Actions（[`.github/workflows/design-gates.yml`](../.github/workflows/design-gates.yml)）完全一致的三道零依赖校验：

```bash
python3 scripts/build_tokens.py --check   # 校验 tokens.css / tokens.typ / 原型 HTML 主题块与 tokens.json SSOT 零漂移
python3 scripts/check_contrast.py         # 校验 8 套主题 × 64 项 = 512 项 WCAG AA / ΔE 门禁及 HTML/ARIA 静态规范
python3 scripts/check_doc_links.py        # 校验全仓 Markdown/HTML 相对路径、#anchor 锚点及品牌 SVG <defs> ID 全局隔离
```
