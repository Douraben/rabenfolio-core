# RabenFolio 产品与架构设计规格书（Design Specification）

- **产品名称**：**RabenFolio**（全球全语种统一名称，不分语种另设译名）
- **引擎 / CLI 名称**：`raben`（`raben-core` / `raben-cli` / `raben-mcp`）
- **版本与日期**：**v1.0 · 2026-12-25**（正式封版设计基线 · 整合版：本文只描述当前设计）
- **设计决策**：关键技术决策以 [ADR](./adr.md) 管理；标 🧪 的条款为 Proposed，待 [Phase 0 Spike](#phase-0-spike) 量化验证后转为 Accepted
- **文档状态**：Accepted（标 🧪 的条款为 Proposed）
- **产品定位**：AI Agent 时代的本地文档/数据审阅与交付工作台 + 开源 Office MCP 引擎
- **产品宗旨**：**小巧、实用、安全、高效**（Compact · Practical · Secure · Efficient）
- **商业路线**：全球化独立产品（Open-Core 开源内核获客 + 桌面端 Pro 买断/订阅 + Publish 云发布与商业授权）
- **主题 Token SSOT**：[`assets/themes/tokens.json`](../assets/themes/tokens.json)
- **架构决策记录**：[ADR 索引](./adr.md) · **Phase 0 Spike 计划**：[spike plan](#phase-0-spike)
- **工程契约子规范索引**：
  - [契约 01：文件存储、多语言 CSV、多 Sheet `.xlsx` 与公式引擎规范](./contracts/01-storage-and-formula-contract.md)
  - [契约 02：ChangeSet 状态机、16 个 MCP Tools Schema、错误码与本地 IPC 协议](./contracts/02-mcp-changeset-ipc-contract.md)
  - [契约 03：离线编译管线、11 语言国际化（含藏文 `bo`）、桌面栈与离线分发](./contracts/03-pipeline-i18n-shipping-contract.md)
  - [契约 04：工程化、测试、供应链与发布](./contracts/04-engineering-and-release-contract.md)

---

## 1. 背景与核心意图（Intent & Why）

传统办公软件（Microsoft Office / LibreOffice / WPS）围绕 `.docx` / `.xlsx` / `.pptx` 等复杂二进制或 OOXML 压缩包构建，对大语言模型读写、语义级局部修改、Diff 审阅和版本回滚极不友好；而 2026 年的云端 AI 办公代理（如 Claude Cowork、Copilot Cowork）存在数据必须上传云端、绑定单一模型厂商、缺乏本地百万行表格算力以及缺少专业可视化审阅精修界面的痛点。

**RabenFolio** 以纯文本与开放 Web 格式作为一等公民：
- **Doc（`.md`）**：语义文档，高 Token 效率，天然适配章节级读写与 Diff；
- **Sheet（`.csv` / `.tsv`）**：纯数据表，与样式解耦，由 Rust Polars 引擎 + 稀疏可变覆盖层提供百万行秒级分析、SQL 查询与直接单元格编辑；
- **Deck（`.html`）**：高表现力交互报告、数据看板与幻灯片，可直接导出董事会级 PDF 或一键发布分享。

RabenFolio 的本质是一个 **Headless Rust 办公内核（`raben-core`）**，通过统一的原子操作与审阅协议，向上同时驱动 **CLI、MCP Server 与类 LibreOffice 清晰骨架的现代桌面工作台**——让外部 AI Agent 负责重体力读写与分析，让人类在本地以极低摩擦完成可视化 Diff 审阅、精准微调与专业交付。

---

## 2. 目标、非目标与反目标（Goals / Non-Goals / Anti-Goals）

### 2.1 目标（Goals）
1. **Local-First 与零锁定**：任意本地文件夹即为工作区，用户磁盘上的 `.md` / `.csv` / `.html` 始终保持 100% 纯净可读，不依赖云端账号或私有数据库。
2. **极速无头引擎（Phase 1）**：提供单二进制 `raben` CLI 与标准 `raben mcp` 服务，支持 100 万行级 CSV 毫秒~秒级探查与 SQL 分析、Markdown 章节级结构化读写与 Patch、HTML DOM 局部更新、`.xlsx ↔ .csv` 转换及 `MD + CSV → HTML/PDF` 编译管线。
3. **人机协同安全审阅与链式工作流（Human-in-the-Loop）**：外部 AI Agent 发起的写操作默认进入 **待审阅变更集（Pending ChangeSet）**，支持多步链式写入合并进同一个 ChangeSet 并在未落盘前“读取自己已暂存的变更（Staged Overlay）”，经人类在桌面端或 CLI 审阅批准后原子落盘并留存本地快照。
4. **专业桌面审阅与交付工作台（Phase 2.0 审阅器 → Phase 2.1+ 编辑器深化，排期见 §10）**：基于 Tauri v2 构建跨平台（macOS / Windows / Linux）桌面端，完整覆盖现代类 Word / Excel / PPT 日常办公刚需——**Doc**（Mermaid / KaTeX、分页打印预览、非侵入式批注）、**Sheet**（百万行全量编辑、Excel 风格 A1 单元格公式引擎与公式栏、筛选冻结、条件格式）、**Deck**（幻灯片缩略图排序、全屏放映快捷键体系、双屏演讲者视图与 PNG/PDF 导出），以及纯 Rust `.docx ↔ .md` 转换。

### 2.2 非目标（Non-Goals · 留待 Phase 2.5 / Phase 3）
- **Phase 2.5**：桌面端内置 BYOK / 本地模型（OpenAI-compatible / Anthropic / Ollama）多步 Tool-Calling AI 对话侧栏。
- **Phase 3+**：移动端（iOS / Android / iPadOS，按营收反馈决定先出 Tauri v2 Mobile 伴侣端还是复用 `raben-core` 接入 Flutter 旗舰移动壳）；`RabenFolio Publish`（HTML 一键加密在线分享）与 `RabenFolio Sync`（端到端加密同步）；`MD → HTML` 增量保留手动修改的双向 DOM 合并编译；团队级 RBAC 与 SSO。

### 2.3 反目标（Anti-Goals · 明确坚决不做）
- **不做**多人实时协同编辑（CRDT / 类 Google Docs 冲突合并引擎），专注单人深度工作与文件夹/Git 协作。
- **不做**传统 `.xlsx` VBA 宏、复杂透视表 XML 100% 像素级保真还原或 Word 复杂排版克隆；传统格式互转只承诺干净的结构化数据、单元格公式与常用样式迁移。
- **不做**自带不限量大模型 Token 的高风险包月订阅；AI 交互主打 **外部 Agent 经 MCP 接入 + 后续内置 BYOK / 本地模型**。
- **不做** LibreOffice 式上千个按钮的多排冗杂菜单栏，以及 HTML 预览画布内嵌 Dreamweaver 式 `contenteditable` 自由拖拽网页构建器（Deck 幻灯片编排维持清晰的“缩略图排序 + 分屏源码 + Click-to-Inspect + AI Patch”模式）。

---

## 3. 架构方案对比与最终决策（Approaches Considered）

| 评估维度 | 方案 A：Rust Core + Flutter 全端 | 方案 B（已选定）：Rust 无头内核 + Tauri v2 桌面端（远期按需接 Flutter 移动壳） | 方案 C：纯 Rust 原生 UI（GPUI / Slint / iced） |
|---|---|---|---|
| **HTML 报告渲染与点选编辑** | 极差：桌面端需桥接原生 WebView，面临 Z-order 下拉菜单遮挡、焦点抢占与 Linux WebKitGTK 坑 | **极佳**：原生运行于浏览器内核，零 Z-order 遮挡，HTML 报告、Tailwind、图表与元素点选天然满血 | 极差：同样缺乏完整现代浏览器渲染引擎 |
| **Markdown 与中文 IME** | 较差：桌面端长文档富文本、跨块选区与中文输入法组合态自研成本极高 | **极佳**：直接复用 TipTap/ProseMirror 与 CodeMirror 6，中文 IME 完美兼容 | 差：缺乏成熟富文本编辑器生态 |
| **百万行 CSV 表格** | 极强（Polars + Flutter 2D Canvas） | **强**（Polars + 稀疏覆盖层 + 前端 HTML5 Canvas 虚拟网格，仅渲染可视区） | 极强 |
| **CLI / MCP 复用** | 强（均独立于 GUI） | **强**（纯 Rust Workspace 编译零依赖单二进制） | 强 |
| **全球独立产品 MVP 周期** | 慢（桌面编辑器与桥接占 60% 精力） | **快 2~3 倍**，适合小团队最快跑通开源获客与商业闭环 | 极慢 |

**决策理由**：选定 **方案 B**。将全部核心壁垒沉淀在零 UI 依赖的 `raben-core` 中；桌面主力端用 **Tauri v2** 换取最高的 HTML/MD/高密度桌面 UI 质量与交付速度；未来若移动端出现重度触控编辑刚需，可无缝挂载 Flutter 壳层并 100% 复用 `raben-core`。

---

## 4. 系统拓扑、仓库策略与目录结构（System Topology & Open-Core Layout）

### 4.1 Open-Core 仓库拓扑策略（私有 Monorepo 双 Cargo Workspace + CI 自动单向开源镜像 · 方案 1）
- **研发单一事实源 + 双 Workspace 隔离（全周期保持）**：内核 `crates/` 与商业桌面端 `apps/desktop/` 始终留在同一个私有 Monorepo（`Douraben/RabenFolio`）中开发联调，同时从第一天起将**根 `Cargo.toml` & `Cargo.lock` 严格限定为纯开源 `crates/*`**（各开源 crate 显式配置 `exclude = ["../../assets/branding/**"]` 以禁止商标资产随 `crates.io` 源码包分发），闭源桌面端 `apps/desktop/src-tauri/` 设为**独立 Cargo `[workspace]`**（以相对路径引用 `../../crates/raben-core` 并维护自己的 `Cargo.lock`），既保证双人团队单 PR 原子联调，又确保公开镜像零闭源依赖泄露且可直接通过 `cargo check --locked`。
- **Phase 1 起自动化公开镜像与方案 1 商标只读展示边界（契约 04 §1.1）**：不在第 8 周手工硬拆双仓，而是在每次 `main` 合入或打版本 Tag 时，由 CI（`git-filter-repo` / Copybara 路径白名单）自动将根 `Cargo.toml`/`Cargo.lock`、`LICENSE-MIT`、`LICENSE-APACHE`、`NOTICE`、`crates/raben-*`、`assets/themes/`、只读品牌展示目录 `assets/branding/`、开源契约文档与校验脚本**单向镜像推送**至公开开源仓库（`Copyright (c) 2026 Raben (Douraben)`，开源代码部分 `MIT OR Apache-2.0` 双许可），既确保公开仓 `README.md` 顶栏徽标与全部文档链接 `check_doc_links.py` 100% 绿灯，又由 CI 守门任务断言镜像内零 `apps/desktop` 闭源路径且可独立 `cargo check --locked`；`NOTICE`、`LICENSE-MIT` 与 `assets/branding/README.md` 明确声明 `RabenFolio` 名称与 `assets/branding/` **Live Sage Suite** 标识保留 100% 品牌与商标著作权（不适用开源授权、禁止商业套壳重分发）。
- **架构解耦强制要求**：`raben-core` 内部**严禁包含任何商业授权检查或水印逻辑**；通过定义清晰的 Trait 扩展点（`ThemeProvider`、`DeliveryHook`、`BrandProvider`），允许 `apps/desktop` 注入闭源 Pro 主题包、批量交付流水线与 Brand Kit 品牌档案（[ADR-0011](./adr.md#adr-0011)）。

### 4.2 Monorepo 目录结构
```text
RabenFolio/
├── LICENSE-MIT / LICENSE-APACHE   # 开源部分 MIT OR Apache-2.0 双许可（Raben (Douraben)）
├── NOTICE                         # Open-Core 授权范围与 RabenFolio 品牌商标保留声明（方案 1 只读镜像）
├── Cargo.toml                     # 纯开源 Rust Workspace（仅含 crates/*，exclude 剔除 assets/branding/**）
├── Cargo.lock                     # 纯开源 Lockfile（无闭源桌面端依赖）
├── docs/
│   ├── README.md                  # 设计与架构文档总导航
│   ├── architecture.md            # 产品与架构设计主规格书（含 Phase 0 Spike 计划）
│   ├── contracts/                 # 01~04 四份工程契约子规范
│   ├── design-system.md           # 品牌、8 套主题 Token 与桌面 UI 蓝图规范
│   ├── adr.md                     # ADR-0001 ~ ADR-0012 架构决策记录总集
│   ├── CHANGELOG.md               # 架构与设计系统演进日志
│   └── prototypes/                # 离线交互原型（全景架构图 + 桌面端 UI 预览）
├── assets/
│   ├── branding/                  # 曜石折纸渡鸦 Logo：母版、图标、命名空间隔离 SVG（只读镜像 · 商标保留）
│   └── themes/                    # 8 套主题 Token（tokens.json v1.4.1 为 SSOT，生成 CSS / Typst）
├── crates/
│   ├── raben-core/                # 纯 Rust 无头核心引擎（零 GUI 依赖，MIT/Apache-2.0）
│   │   ├── src/workspace/         # 工作区边界校验、受保护路径黑名单、Workspace Trust、Staged Overlay VFS
│   │   ├── src/snapshot/          # 独立内容寻址快照引擎（(文件, Sidecar) 原子配对，不污染用户 .git）
│   │   ├── src/doc_md/            # Markdown AST (comrak) + 章节寻址 + 局部 Patch
│   │   ├── src/sheet_csv/         # Polars LazyFrame/SQL + 百万行稀疏可变覆盖层 + Excel A1 公式解析与 DAG 求值引擎 (formula/) + Sidecar 元数据
│   │   ├── src/deck_html/         # HTML DOM 寻址/局部 Patch + 模板 Trait + 安全策略
│   │   ├── src/pipeline/          # MD + CSV -> HTML/PDF 单向编译管线（含 TypstWorld 沙箱与 data-raben-cite 数字血缘注入）
│   │   ├── src/compat_io/         # Phase 1: XLSX <-> CSV；Phase 2: 纯 Rust DOCX <-> MD
│   │   ├── src/changeset/         # 审阅变更集（多步分组、Staged Blobs、乐观并发校验）
│   │   └── src/tools/             # 统一 ToolRegistry 与 JSON Schema（MCP / CLI --schema / 未来内置AI同源共享）
│   ├── raben-cli/                 # 单二进制 CLI（入口命令 `raben`，含 `--schema` / `init` / `check` / `trust` / `mcp`）
│   ├── raben-mcp/                 # MCP Server 实现（stdio + 可选 loopback HTTP）
│   └── raben-ipc/                 # 本地事件桥（MCP/CLI 提交 ChangeSet 后毫秒级通知桌面端）
└── apps/
    └── desktop/                   # Tauri v2 桌面工作台（闭源商业层与 Pro 插件隔离在此）
        ├── src-tauri/             # 独立 Cargo [workspace]，路径引用 ../../crates/raben-core & raben-ipc
        └── src/                   # Web 前端（高密度桌面 UI、MD/CSV/HTML 视图、Diff 审阅）
```

### 4.3 进程与实时联动机制
- **无 GUI 独立模式**：用户直接运行 `raben <subcommand>` 或由 Claude Code / Cursor / Antigravity 拉起 `raben mcp`，零 GUI 依赖、毫秒级启动。
- **GUI 协同模式**：桌面端启动时，在本地监听仅限当前用户的 IPC 端点（Unix Domain Socket / Windows Named Pipe；端点与随机 Session Token 写入**用户私有运行时目录**下的 `<ws_hash12>.json`，创建与连接时强制 `lstat` 校验 `0700` 目录所有权与 `O_NOFOLLOW` 防符号链接劫持，工作区内不存放任何令牌，详见契约 02 §4.1–4.2）。外部 `raben mcp` / `raben-cli` 对同一工作区提交或追加 `ChangeSet` 时，通过本地 IPC 推送实时刷新事件；桌面端未运行时，变更集直接持久化至 `.raben/changesets/`，下次打开自动加载。

---

## 5. 核心数据模型与协议（Core Data Model）

### 5.1 工作区目录与快照隔离（Workspace & Snapshots）
任意本地目录均可作为工作区。RabenFolio 仅在根目录按需创建隐藏目录 `.raben/`：

```text
<workspace>/
├── report.md                      # 100% 纯净 Markdown
├── data/sales.csv                 # 100% 纯净 RFC 4180 CSV（始终存求值后结果值）
├── deck/q4-review.html            # 100% 独立可浏览/可放映 HTML
└── .raben/                        # RabenFolio 状态（部分提交、部分忽略，见 ADR-0002）
    ├── .gitignore                 # 自动生成：只忽略下方 ❌ 本地私有目录
    ├── workspace.toml             # ✅ 随项目提交：工作区配置（默认写策略、模板路径、可选 [mounts] 只读挂载别名等）
    ├── meta/                      # ✅ 随项目提交：公式·格式·图表（sheets/）、批注（docs/）、视图偏好（decks/）
    ├── changesets/                # ❌ 本地：待审阅/历史 ChangeSet JSON、暂存产物 blobs/、commit.journal
    ├── snapshots/                 # ❌ 本地：内容寻址安全快照（zstd 压缩 + manifest.jsonl）
    ├── recovery/                  # ❌ 本地：崩溃草稿
    ├── locks/                     # ❌ 本地：工作区写锁
    └── cache/                     # ❌ 本地：Staged Overlay 物化缓存（有上限）、state/（哈希、指纹、公式结果缓存、formula-deps.json 跨表公式反向依赖图、浏览位置）
```

> **提交规则**：`meta/` 只存人有意编辑的声明性语义（公式、格式、批注、视图配置），随项目进入 Git，`git clone` 后完整可用（预留 `raben git-merge-driver` 支持多人分支语义级三路合并，契约 01 §2.6）；凡是每次保存或浏览都会变化的字段（哈希、指纹、计算结果缓存、跨表反向依赖索引、最后打开位置）一律写入本地 `cache/state/`，避免无意义的 diff 与合并冲突（[ADR-0002](./adr.md#adr-0002)）。

**关键安全与跨平台一致性约束**：
- **绝不向用户现有的 `.git` 仓库自动写入垃圾 commit**。每次修改落盘前，自动将原文件快照存入 `.raben/snapshots/` 以支持一键回滚；若目录本身含 `.git`，UI 可额外只读展示 Git Diff。
- **路径逃逸防护、受保护控制路径黑名单、受信任只读挂载与 Zero-PII 画像**：`raben-core` 对所有来自 CLI/MCP 的路径执行 `canonicalize` + 根目录前缀强校验，拒绝 `../` 或越界符号链接，并**无条件禁止外部写入/删除工作区内的受保护控制路径**（`.git/**`、`.raben/**` 原始文件、`.mcp.json`、`.gitattributes`、`.gitignore`、`.cursor/**`、`.claude/**`、`.vscode/**`、`.github/**`，违者报 `ERR_PATH_ESCAPE`，契约 01 §1.2）；`workspace.toml` `[mounts]` 指向工作区外路径时必须获本机 `trusted_workspaces.json` 显式授权（否则忽略并报 `W_UNTRUSTED_MOUNT_IGNORED`），MCP `roots/list` 拒绝系统与敏感凭据目录且全部挂载点**永远锁定为只读**（契约 01 §1.3）；`workspace.toml` `[privacy]` 支持 Zero-PII 零样本行出境与敏感列掩码（契约 01 §1.4）。
- **跨操作系统 `CRLF / LF` 双层哈希分工（契约 01 §2.1 / §2.5 / §3.2）**：本机乐观并发锁（`base_hashes`、`last_csv_sha256`）使用磁盘原始字节 SHA-256；随交付物进 Git 的跨机语义摘要（`data-raben-cite` 的 `source_sha12` 与 Markdown `section_sha`）统一在解码后 `\r\n → \n` 归一化的 UTF-8 逻辑字节流上计算 SHA-256，并在写回已有 CSV 时原样保留文件换行符风格（`line_ending: lf | crlf`）。

### 5.2 Markdown 语义寻址与类 Word 现代文档能力（Doc `.md`）
- **解析器与语义寻址**：基于 `comrak`（CommonMark + GFM 表格、任务列表、脚注、YAML Frontmatter）。每个标题生成确定性 ID：`h<level>:<github-slug>#<occurrence>`（如 `h2:revenue-breakdown#0`）。章节范围从该标题行起，至下一个同级或更高级标题前一行止。
- **富内容与学术/技术刚需（编译管线 Phase 1.5 · 桌面实时预览 Phase 2.0）**：
  - 完整 GFM 扩展：表格可视化增删行列与对齐、任务列表、脚注、Callout 提示框、代码块语法高亮（含一键复制）；
  - **Mermaid 图表实时渲染**：原生预览流程图/时序图/甘特图/ER 图等，编译 HTML/PDF 时默认**预渲染为静态矢量 SVG**（零运行时 CDN 依赖）。CLI 无可用渲染器时：HTML 回退内联离线 Mermaid 运行时；PDF 不能执行脚本，默认输出“占位框 + 源码”并告警，`--strict` 时报错（契约 03 §1.1）；
  - **LaTeX 数学公式**：支持行内 `$...$` 与块级 `$$...$$`。公式源码以 LaTeX 为准：HTML 由离线 KaTeX 渲染，PDF 经 `LaTeX → Typst math` 转换，无法转换的公式自动改用 KaTeX 预渲染 SVG，CI 以黄金样例比对两者一致性（契约 03 §1.1）；
  - **本地图片资产管理**：拖拽或粘贴图片自动归档至文档同级相对路径 `assets/`，并插入标准 Markdown 图片链接。
- **类 Word 排版与出版刚需（Phase 2.0，详参 §5.5）**：
  - 支持 **流式专注模式（Flow Mode）** 与 **纸张页面模式（Page Mode · 真实比例 A4/Letter 纸张阴影卡片）** 一键切换；
  - 通过文档顶部 YAML Frontmatter `page:` 块声明纸张、边距、1/2/3 分栏、中文首行缩进 `2em`、一键商务封面、目录、动态页眉页脚与水印，支持 `<!-- pagebreak -->` 显式分页与 `<!-- page: landscape -->` / `<!-- page: portrait -->` 跨引擎局部横向插页（HTML 与 Typst 双端一致；内嵌原始 HTML 遵循双端白名单，超限块在 PDF 侧退化告警 `W_RAW_HTML_DEGRADED`，契约 03 §1.1.1），磁盘 `.md` 始终保持纯净。
- **类 Word 审阅与高效编辑（Phase 2.1+）**：
  - 随选区/光标联动的上下文格式工具栏与高频快捷键（`Ctrl/Cmd+B/I/K/F/S/P`；替换为 Windows/Linux `Ctrl+H`、macOS `Cmd+Option+F`；命令面板 `Ctrl/Cmd+Shift+P`，完整映射见契约 03 §3.2）；
  - 全文查找与替换（支持大小写/全词/正则）；
  - **非侵入式文档批注（Comments / Annotations）**：按对齐 W3C Web Annotation `TextQuoteSelector`（`exact / prefix / suffix`）的文本锚点与章节存储于 `.raben/meta/docs/`（契约 01 §2.2），不污染原 `.md`，支持选中批注一键交由外部/内置 AI 定向改写并走 ChangeSet 审阅。

### 5.3 CSV 引擎、百万行编辑、Excel 公式引擎与 Sidecar 元数据（Sheet `.csv`）
- **磁盘纯净原则**：磁盘上的 `.csv` 始终为标准 RFC 4180 纯文本，且**始终存储求值后的真实结果值**，确保 Python / Polars / DuckDB / Git / AI 直读数据 100% 准确无公式字符串干扰。
- **内存分析引擎**：**Polars**（`LazyFrame` 流式扫描 + `polars-sql`），负责高速统计画像、筛选、排序、分组聚合与 SQL 查询。
- **百万行全量直接交互编辑架构（`SheetEditOverlay` · 已拍板，Phase 2.0 起）**：
  - 鉴于 Polars Arrow 内存列式缓冲区不可变，必须在 `raben-core/src/sheet_csv/` 内设计独立的**稀疏可变覆盖层（Sparse Mutable Overlay Engine）**：
    1. **逻辑行索引（Logical Row Map）**：维护基础行区间与新插入行的分段索引，实现百万行场景下的 O(log N) 行插入、行删除与列增删，无需全表重排；
    2. **稀疏单元格覆盖表**：`HashMap<(LogicalRowId, ColId), CellValue>` 仅存储被修改过的单元格值及类型校验状态；
    3. **命令式撤销/重做栈（Undo/Redo Stack）**：支持单格编辑、批量粘贴、增删行列的可逆事务操作；
    4. **视口合成与二进制通道（🧪 ADR-0008）**：前端 Canvas Grid 以 tile（64 行 × 32 列）为单位请求视口，内核把 Polars 基础分片与稀疏覆盖层合并后，经 **Tauri v2 `Channel` 推送二进制列式帧**（不走 JSON `invoke`），并按滚动方向预取 ±2 屏；帧率承诺为 **全平台 60fps 保底、高刷设备尽力 120fps**；Canvas 之上叠加视觉隐藏的 ARIA `grid` 镜像，保证读屏软件与键盘可访问；
    5. **SQL 联动**：存在未保存脏编辑时，`csv_query_sql` 先将稀疏覆盖层按需物化/合并至 Polars `LazyFrame` 再执行查询，保证“所见即所查”；
    6. **流式安全写回**：保存时先触发 `.raben/snapshots/` 快照，再按分块流式将“基础行 + 覆盖层（含公式求值后结果）”写出至同目录临时文件，最后执行原子 `rename` 替换原 CSV，防止中途崩溃损坏数据。
- **Excel 风格双层公式引擎（`sheet_csv/formula/` · Phase 1.5 内核 21 函数 / Phase 2.1+ 完整交互与 40+ 函数）**：
  1. **磁盘纯净与 `.xlsx` 公式无损互通**：单元格公式稀疏存储于 Sidecar `cell_formulas`（如 `"C5": "=SUM(C2:C4)"`），磁盘 `.csv` 仅保存求值后的真实结果值；导出 `.xlsx` 时由 `rust_xlsxwriter` 写入**真正的原生 Excel 公式**，导入 `.xlsx` 时由 `calamine` 同时还原结果值与公式定义。
  2. **A1 公式解析与稀疏 DAG 增量重算**：支持相对/绝对引用（`A1`, `$A$1`）、区域（`A1:A10`）、整列（`B:B`）与跨表引用（`'sales.csv'!B2:B100`）；维护依赖图（DAG）实现增量重算、循环引用检测与标准错误码（`#REF!`, `#DIV/0!`, `#VALUE!`, `#NAME?`, `#CYCLE!`）；增删行列及拖拽填充柄（Fill Handle）时自动平移相对引用坐标。
  3. **Phase 2.1+ 内置 40+ 高频 Excel 函数**（Phase 1.5 先交付其中 21 个，清单见契约 01 §6.5）：
     - 数学与统计：`SUM`, `AVERAGE`, `COUNT`, `COUNTA`, `COUNTIF`, `SUMIF`, `SUMIFS`, `COUNTIFS`, `MIN`, `MAX`, `MEDIAN`, `ROUND`, `ABS`, `SQRT`, `MOD`, `PRODUCT`, `SUMPRODUCT`；
     - 逻辑：`IF`, `IFS`, `AND`, `OR`, `NOT`, `IFERROR`, `IFNA`, `SWITCH`；
     - 查找引用：`VLOOKUP`, `XLOOKUP`, `INDEX`, `MATCH`；
     - 文本与日期：`CONCAT`, `TEXTJOIN`, `LEFT`, `RIGHT`, `MID`, `LEN`, `TRIM`, `UPPER`, `LOWER`, `SUBSTITUTE`, `TEXT`, `TODAY`, `NOW`, `DATE`, `YEAR`, `MONTH`, `DAY`, `DATEDIF`。
  4. **百万行列级公式加速**：整列派生公式与大范围填充公式自动下推至 **Polars 向量化表达式**求值，避免逐格循环拖慢百万行表格。
  5. **唯一权威语义（ADR-0005）**：Excel 语义由标量解释器定义；Polars 下推只是优化，仅对通过“标量 vs 向量”差分测试的白名单函数启用（`ROUND` 仅限 `num_digits == 0` 纯有限数值列）。列级派生改用 **Excel 结构化引用公式**（`column_formulas`，如 `=([@revenue]-[@cost])/[@revenue]`），不再使用 SQL 表达式派生列，避免两套公式语言并存。
  6. **表头与行锚定**：`header_row: true` 时 A1 第 1 行即表头；声明 `row_key` 后单格公式同时记录主键锚点，外部插入、删除、排序行后可自动重定位。推荐顺序：列级公式 > 主键锚定单格公式 > 纯 A1 单格公式。
  7. **跨表引用反向索引与同事务级联重算（契约 01 §6.6）**：因磁盘 `.csv` 持久化的是求值结果，本地 `.raben/cache/state/formula-deps.json` 维护工作区跨 CSV 反向依赖图；上游 CSV 保存或经 ChangeSet 提交时同事务按拓扑序级联重算受影响的下游 CSV（MCP 对应 `csv_cascade_recalc`），拆包（Split）排除上游变更时阻断过期下游产物（`ERR_CHANGESET_DEPENDENT_STALE`）。
  8. **易失函数冻结语义（契约 01 §6.7）**：`TODAY()` / `NOW()` 在普通打开文件或 `git clone` 后重建 `cache/state` 时一律冻结为磁盘 CSV 既有结果值，仅在编辑该单元格或显式执行重算（`raben csv recalc --volatile` / `recalculate_volatile=true`）时更新，确保只读打开工作区绝不产生 Git 脏改动。
- **类 Excel 日常交互刚需（公式栏与选区聚合 Phase 2.0；冻结、筛选、条件格式 Phase 2.1+）**：
  - 顶部 **公式编辑栏（Name Box + `fx` 输入框，支持鼠标框选区域自动回填坐标）**；
  - 框选任意区域时，底部状态栏即时显示聚合指标（`SUM / AVG / COUNT / MIN / MAX`）；
  - **冻结窗格（多行 / 多列）**、表头下拉 **自动筛选与多列排序（AutoFilter）**、单元格查找替换；
  - 数字 / 货币 / 百分比 / 日期 / 对齐格式化、**条件格式（色阶 / 数据条 / 阈值高亮规则）**；
  - 与 Excel / Google Sheets 互通的剪贴板复制粘贴（TSV / HTML 格式）。
- **非侵入式 Sidecar 元数据**：默认存放在 `.raben/meta/sheets/<normalized-rel-path>.meta.json`（支持命令导出为同目录便携文件；`source_kind` 默认 CSV/TSV 并向后预留 Parquet / DuckDB / SQLite / JSONL 表格式扩展，见契约 01 §2.6；漂移检测用的哈希、指纹、公式结果缓存与 `formula-deps.json` 存于本地 `.raben/cache/state/`，见契约 01 §2.5）：

```json
{
  "version": 1,
  "source_path": "data/sales.csv",
  "delimiter": ",",
  "encoding": "utf-8",
  "schema_overrides": {
    "zip_code": "Utf8",
    "order_id": "Utf8"
  },
  "view": {
    "column_widths": { "region": 140, "revenue": 120 },
    "pinned_columns": ["order_id"],
    "frozen_rows": 1,
    "frozen_cols": 1,
    "default_sort": [{ "column": "revenue", "descending": true }]
  },
  "print_page": {
    "size": "A4",
    "orientation": "landscape",
    "margins": "narrow",
    "fit_width": 1,
    "fit_height": 0,
    "repeat_header_rows": 1,
    "gridlines": true,
    "show_row_col_headers": false
  },
  "column_formats": {
    "revenue": { "kind": "currency", "currency": "USD", "decimals": 0, "align": "right" },
    "margin_rate": { "kind": "percent", "decimals": 2, "align": "right" }
  },
  "conditional_formats": [
    {
      "id": "cf_margin_alert",
      "column": "margin_rate",
      "kind": "threshold",
      "op": "lt",
      "value": 0.2,
      "style": { "fg": "#C93B3B", "bg": "rgba(201,59,59,0.12)" }
    }
  ],
  "cell_formulas": {
    "B10": "=SUM(B2:B9)",
    "C10": "=AVERAGE(C2:C9)",
    "D10": "=IFERROR(SUMIF(A2:A9,\"APAC\",B2:B9)/B10,0)"
  },
  "header_row": true,
  "row_key": "order_id",
  "column_formulas": {
    "margin_rate": "=IFERROR(([@revenue]-[@cost])/[@revenue],0)"
  },
  "charts": [
    {
      "id": "rev_by_region",
      "type": "bar",
      "sql": "SELECT region, SUM(revenue) AS total FROM self GROUP BY region ORDER BY total DESC",
      "x": "region",
      "y": "total"
    }
  ]
}
```

### 5.4 HTML 交付模型、类 PPT 现代演示与安全沙箱（Deck `.html`）
- **双模式与语义结构**：通过根节点属性 `data-raben-deck="report|slides"` 区分交互报告与幻灯片模式；核心卡片/图表/章节带有 `data-raben-block="<block-id>"` 语义标识。在 `slides` 模式下：
  - 每页采用标准 `<section class="rf-slide" data-raben-block="slide-N">`；
  - 演讲者备注采用 `<aside class="rf-notes">...</aside>`；
  - 渐进动画步进采用 `data-raben-step` 属性；
  - 演示画布支持 **16:9（默认）/ 4:3 / 16:10** 比例自适应缩放居中。
- **左侧幻灯片缩略图排序条（Slide Sorter · Phase 2.1+）**：实时展示各页缩略图，支持点击切页、**拖拽重排页面顺序（安全重排 HTML `<section>` 块）**、新建预设商务版式页（封面 / 双栏 / 左图右文 / KPI 大屏 / 图表页 / 致谢页）、复制页与删除页。
- **全屏沉浸放映与演讲快捷键体系（放映运行时 Phase 1.5；演讲者视图 Phase 2.1+）**：
  - `F5`（从头全屏放映）/ `Shift+F5`（从当前页放映）/ `Esc`（退出）；
  - `→` / `↓` / `Space` / `PageDown`（下一页或下一步渐进展示）、`←` / `↑` / `PageUp`（上一页）、`Home` / `End`（首末页）；
  - `B`（黑屏暂停）/ `W`（白屏暂停）；
  - `G`（网格总览快速跳转）；
  - `L`（激光笔光标）与临时屏幕圈画笔（仅作用于放映覆盖层，不改源码）；
  - `S`（**双屏演讲者视图 Presenter View**：独立窗口同步显示当前页、下一页预览、演讲者备注与计时器 / 时钟）。
- **可独立放映的离线产物与多样导出**：编译产出的离线单文件 `.html` 自动内联轻量放映脚本（发给任何人双击浏览器即可按 `F5` / 方向键全屏演示）；支持高保真一页一幅 **PDF** 及单页 / 全套高清 **PNG** 导出。
- **安全与编辑边界保持明确**：维持 **“缩略图排序 + 分屏源码（CodeMirror 6）+ 沙箱实时预览 + Click-to-Inspect 点选检查器”**——点击预览中的任意块，通过受白名单限制的 `postMessage` 回传 `data-raben-block` / CSS 路径，在右侧 Inspector 修改文案/预设样式或一键发给外部/内置 Agent 生成局部 HTML Patch。**Phase 2 不做预览画布内的 `contenteditable` 富文本直编或自由拖拽网页构建器**；用户 HTML 预览严格运行在无 Tauri `invoke` 权限 + 严格 CSP 的隔离沙箱上下文中；导出 / 分享的单文件 HTML 默认净化文档内 `<script>`、内联 `<svg>`（`<foreignObject>` / `on*=` / 外链 `href`）及 CSS 外链 `url()` 信标并写入 CSP `<meta>`，`--allow-scripts` 才放行（契约 03 §1.6）。

### 5.5 全球化纸张、页面排版与三格式统一打印预览（Page Setup & Unified Print Preview）
RabenFolio 建立跨 **Doc / Sheet / Deck** 统一的页面排版与打印预览系统（全局快捷键 `Ctrl/Cmd + P`），底层让**打印预览、实体打印机与矢量 PDF 导出共享同一个排版引擎的输出**（预览即最终产物），同时保持纯文本文件无污染。

> **排版引擎分工（🧪 [ADR-0004](./adr.md#adr-0004)）**：**Doc / Sheet** 的打印与 PDF 由内嵌的 **Typst**（纯 Rust）排版引擎生成，桌面端打印预览直接显示 Typst 输出，三平台一致，CLI 也不依赖系统浏览器。**Deck** 为固定尺寸一页一幅，走浏览器引擎。编辑态 Page Mode 是“近似分页视图”，以打印预览为准。下文的 `@page` 写法作为 HTML 产物的便携打印样式保留（WebKit 系不支持 `@page` 页边距盒，HTML 打印中的动态页码为尽力而为）。

#### 1. 全球化纸张与画布规格体系（首次启动按系统地区默认选用 `A4` 或 `Letter`）
| 类别 | 内置标准预设 | 典型使用场景 |
|---|---|---|
| **ISO 国际纸张** | **`A4`**（`210×297mm`，亚欧默认）、`A3`（`297×420mm`）、`A5`（`148×210mm`）、`B5`（`176×250mm`） | 日常报告、宽数据表、手册与长文档 |
| **北美 ANSI 纸张** | **`Letter`**（`8.5×11in`，北美默认）、`Legal`（`8.5×14in`）、`Tabloid`（`11×17in`） | 欧美商务合同、公文与美标宽表 |
| **Deck 演示画布** | **`16:9`**（默认宽屏）、`16:10`、`4:3`、`A4 横版`（咨询/投研汇报风） | 全屏放映与一页一幅 PDF 交付 |
| **自定义规格** | 任意 `宽 × 高`（支持 `mm / cm / in / px`）+ **纵向 / 横向** 一键切换 | 海报、票据与自定义简报 |

#### 2. 页面排版参数（右侧 Page Setup 面板可视化调节）
- **页边距（Margins）**：标准（`25.4mm`）、窄（`12.7mm`）、适中、宽、**装订镜像（`mirrored`，支持奇偶页内外侧装订线 `gutter`）**及四边自定义；纸张页面模式下支持顶部水平标尺微调。
- **版心与分栏**：`1 / 2 / 3` 栏布局（含栏间距与分割线）、中文首行缩进 `2em`、中西文混排微距、字号与行距阶梯预设。
- **动态页眉 / 页脚三栏插槽（开源原语 · Phase 1.5）**：支持变量 `{{title}}`、`{{author}}`、`{{section}}`（自动抓取当前一级章节名）、`{{date}}`、`{{page}}`、`{{total_pages}}`，支持**首页不同**与**奇偶页不同**；`page.logo` 可在页眉放 **1 个**本地 Logo（Free 可用）。多套品牌档案、封面模板、法务页脚与 Logo 水印属于 Pro **Brand Kit**（Phase 2.0，[ADR-0011](./adr.md#adr-0011)）。
- **封面、显式分页与局部横向插页**：读取 Frontmatter 一键生成商务封面页；显式分页符使用 `<!-- pagebreak -->`；支持基于跨引擎指令 **`<!-- page: landscape -->` / `<!-- page: portrait -->`**（HTML 编译为 CSS Named Page、Typst 编译为 `#set page(flipped: true/false)`，契约 03 §1.1.1）在纵向报告中单独把某张超宽 CSV 表格或大型 Mermaid 架构图设为横向页。
- **纸面质感与水印**：电子阅读 / PDF 可选主题纸色，实体打印默认自动切回纯白 `#FFFFFF` 省墨；支持斜向半透明文字水印（基础文字水印归 **Free**；Logo 斜纹水印随 Brand Kit 归 **Pro**）。

#### 3. 三格式无污染存储约定
- **Doc（`.md`）**：存于文档顶部标准 YAML Frontmatter `page:` 块（兼容 GitHub / Obsidian，随文件进 Git；另可选声明 `params:` 作为只读参数化报告默认变量，契约 03 §1.2）：
  ```yaml
  ---
  title: Q4 Executive Financial Review
  author: RabenFolio Analytics
  params:
    region: "APAC"          # 可选：供 raben-view / 内联 SQL 以 $region 类型化标量绑定（Pro 批量交付基石）
  page:
    size: A4                # A4 | Letter | A3 | A5 | B5 | Legal | Tabloid | custom
    orientation: portrait   # portrait | landscape
    margins: normal         # normal | narrow | wide | mirrored | { top: 20mm, ... }
    columns: 1              # 1 | 2 | 3
    cover: true             # 自动生成封面页（首页不显页眉页码）
    toc: true               # 自动生成目录
    logo: assets/logo.svg   # 可选：页眉左侧 1 个本地 Logo（开源原语）
    header: "{{title}} | {{section}}"          # 字符串 = 居中；也可写 { left, center, right }
    footer: "Confidential · Page {{page}} / {{total_pages}}"
    watermark: "DRAFT"
  ---
  ```
- **Sheet（`.csv`）**：存于 Sidecar `.raben/meta/sheets/<path>.meta.json` 的 `print_page:` 节点（见 §5.3 JSON 示例）；导出 `.xlsx` 时由 `rust_xlsxwriter` 自动写入 Excel 原生页面设置（纸张、横向、缩放到一页宽、重复表头行）。
- **Deck（`.html`）**：写入 HTML 根属性 + 标准 `@page` CSS 块，脱离 RabenFolio 用任意浏览器打开打印亦精确分页。

#### 4. 三格式统一打印预览（全局 `Ctrl/Cmd + P`）
- **统一布局**：左画布实时分页预览（真实纸张比例阴影、`50%~200%` 缩放、单页 / **双页对开校样**、页码跳转）；右控制栏统一配置目标输出（系统打印机 / 直接导出矢量 PDF）、纸张、方向、边距、页眉页脚与页码范围（全部 / 当前页 / `1-3, 5`）。
- **Doc 专属**：编辑态提供 **Flow（流式专注）** 与 **Page（真实比例纸张卡片）** 双视图；打印自动防标题孤行（`break-after: avoid`）及代码块 / 表格 / Mermaid / KaTeX 跨页截断，可选是否一并打印侧栏批注。
- **Sheet 专属**：默认采用横向 + **所有列缩放到一页宽（Fit All Columns on One Page）**、**每页重复表头行（Repeat Header Row）**；支持选择打印范围（当前筛选可见 / **仅打印框选区域 Print Selection** / 指定行段）；提供网格线 / 行号列标 / 条件格式开关；内置 **大表防误打护栏**（超安全阈值如 `>2,000` 行或预计 `>50` 页自动拦截并提示先筛选、选区或限制页数）。
- **Deck 专属**：长报告保护 KPI 卡片与图表整块不断页；幻灯片模式支持三种版式——**整页满幅（1 Slide/Page）**、**讲义拼版（Handout：每张 A4 排 2 / 4 / 6 页）**、**演讲者备注页（Slide + Notes）**；提供 **省墨浅色打印开关（Ink-Saver / Force Light Print）**，将暗色主题一键转白底黑字输出，并自动把暗色主题图表色板重映射为默认浅色主题 `lapis-sand` 的 `--rf-chart-1..6` 以保证纸面对比度 `≥ 3.0:1`（契约 03 §1.2）。

---

## 6. 三格式联动语法与单向编译管线（Cross-Format Linking & Delivery）

### 6.1 Markdown 引用 CSV 与可验证数字血缘（`data-raben-cite`）
````markdown
```raben-view
source: data/sales.csv
sql: SELECT region, SUM(revenue) AS total FROM self GROUP BY region ORDER BY total DESC LIMIT 5
render: table   # 可选: table | chart:bar | chart:line | chart:pie | kpi
title: "Q4 Top 5 Regions by Revenue"
```
````

内联指标引用：
```markdown
本季度总营收达到 `{{raben: data/sales.csv | SELECT SUM(revenue) FROM self | format=currency:USD }}`。
```

- **数字血缘、参数化绑定与防幻觉可溯源引用（契约 03 §1.2）**：每个 `{{raben: ...}}` 内联指标与 `raben-view` 图表/表格（支持引用工作区 CSV 或只读挂载 `@alias/...`，以及由 AST 层类型化标量绑定的 `$param` 参数占位符）在编译产物中自动附带 `data-raben-cite` 结构化溯源元数据（源 CSV 路径、基于 `\r\n → \n` 逻辑字节流计算的跨平台一致 `source_sha256` 前缀、绑定后求值 SQL、匹配行数与编译时间戳）；HTML 报告支持悬停浮层核验口径，桌面工作台支持**点击任一数字一键跳转至对应源 CSV 单元格或 SQL 查询视图**，让每一份由 AI 生成的管理层交付物都具备 100% 可审计的数字血缘。

### 6.2 编译语义与交付管线（架构决策：单向全量重编译）
- **重编译语义与可复现构建**：`MD + CSV → HTML` 严格定义为**单向无状态全量编译**（`MD` 与 `CSV` 为单一事实源）。当源 `.md` 或 `.csv` 更新后重新运行 `deck build` 时，会生成完整的目标 `.html` 并经由 ChangeSet（或带快照的覆盖）交付；用户在旧 `.html` 上做过的手动微调会安全保留在 `.raben/snapshots/` 中并可通过 Diff 对比。当设置环境变量 `SOURCE_DATE_EPOCH` 或传入 `--reproducible` 时，CSP `nonce` 由 `BLAKE3("raben-csp-nonce", 输入哈希)` 确定性派生且编译时间戳固定，实现逐字节可复现交付（契约 03 §1.6）。增量保留外部手工 DOM 改动的双向合并编译留待 Phase 3+ 评估。
- **离线单文件 HTML 产物**：编译后的 `.html` 内联主题 CSS、**Mermaid 预渲染矢量 SVG、KaTeX 离线 CSS/字体子集（按需）**、轻量图表脚本与**幻灯片全屏放映键盘运行时**，**断网环境下可 100% 正常打开与演示**。
- **传统办公格式双向兼容（`compat_io`，纯 Rust、零外部依赖）**：
  - **Phase 1**：`.xlsx → .csv`（仅结果值，`calamine`）。
  - **Phase 1.5**：`.xlsx ↔ .csv` 含公式——导入时 `calamine` 同时还原结果值与白名单原生公式至 Sidecar `cell_formulas`（凡含远程 URL / UNC / DDE / `WEBSERVICE` 等外部或危险公式一律隔离至 `disabled_formulas` 并附 `W_ACTIVE_CONTENT`，契约 01 §4.2）；导出时 `rust_xlsxwriter` 写回原生 Excel 公式（非公式的 `=+-@` 开头普通文本格强制以 `write_string` 写出防公式注入），并应用 Sidecar 列宽 / 格式 / 筛选 / 条件格式及 `print_page` 页面设置（`set_landscape` / `fit_to_pages` / `repeat_rows`）。`.md` / Sheet → `.pdf` 由内嵌 Typst 生成（🧪 ADR-0004，无需浏览器）；Deck `.html` → `.pdf` 桌面端用内置 WebView 打印，CLI 自动探测系统 Chromium 系浏览器（预净化内联沙箱内相对资源 + `--host-resolver-rules` 进程断网，契约 03 §1.4）。
  - **Phase 2.1+**：**`.docx ↔ .md`** 双向结构化转换（标题、段落、列表、表格、本地图片、页眉页脚，不依赖 `pandoc`）。

---

## 7. 人机协同审阅与链式暂存协议（ChangeSet & Staged Overlay）

### 7.1 默认写策略与工作区本地信任分级（Write Policy & Workspace Trust）
在 `.raben/workspace.toml` 中配置：
- **`review`（默认）**：所有经 MCP 或 CLI `--stage` 发起的写操作仅写入 `.raben/changesets/`，**绝不静默覆盖磁盘原文件**。
- **`auto`（须通过本机私有 Workspace Trust 授权）**：直接落盘，但强制先写 `.raben/snapshots/` 快照（含配对 Sidecar）并通知桌面端可一键撤销。**安全护栏（防 `.mcp.json` 参数注入 · 契约 01 §1.2）**：随仓库提交的 `workspace.toml` 与项目级 `.mcp.json` 均不得绕过信任边界——**对于 `raben mcp` 服务进程，无论 `auto` 来自 `workspace.toml` 还是命令行 `--write-mode auto`，只要该工作区规范化路径未记录在本机私有 `~/.config/raben/trusted_workspaces.json` 中，内核一律强制降级为 `review`** 并返回 `W_UNTRUSTED_AUTO_POLICY_DOWNGRADED`；`raben init --agent-skill` 生成的 `.mcp.json` 默认固定 `--write-mode review`。
- **`readonly`**：禁用所有写工具（只读参考挂载 `[mounts]` / MCP `roots` 无论主工作区何种策略均强制 `readonly`）。

### 7.2 链式多步操作与 Staged Overlay 语义（架构决策 · 解决连续多步 Agent 工作流）
为确保外部 Agent 可以顺畅完成“**清洗 CSV → 查询新列 → 更新 MD 多个章节 → 编译 HTML/PDF 交付物**”一整条链式任务，而无需每一步中途打断人类批准：
1. **ChangeSet 分组（Grouping）**：所有写入类 MCP 工具均提供可选参数 `changeset_id`。
   - 省略 `changeset_id`：创建新的 `pending` ChangeSet 并返回其 ID；
   - 传入已有 `pending` 的 `changeset_id`：将本次操作按序追加至同一 ChangeSet 的 `operations[]` 尾部，最终作为一份**逻辑完整的变更单**供人类一次性审阅。
2. **读己所写（Read-Your-Own-Staged-Writes Overlay）**：所有只读/查询/编译工具（`md_get_outline`、`md_read_section`、`csv_profile`、`csv_query_sql`、`html_inspect_dom`、`deck_build_and_export`）均支持可选参数 `changeset_id`。
   - 传入 `changeset_id` 时，`raben-core` 通过内置的 **Staged Overlay VFS** 在内存中按序重放该 ChangeSet 的所有前置操作（叠加在磁盘基线之上），使后续 Patch、Polars SQL 查询或 Deck 编译能直接看到前面刚新增的列或刚改过的章节；
   - 省略时，严格读取磁盘已提交状态。
3. **同文件多步与乐观并发校验**：
   - 每个目标文件（及涉及 Sidecar 修改时的配对 `.meta.json` 原子对）在 ChangeSet 中**首次被触达时**记录磁盘原始字节 `base_sha256`（所有新建文件操作统一写入 `"absent"` 哨兵，防止 `pending` 期间同名文件被外部创建而在 `Accept` 时发生 TOCTOU 覆盖，契约 02 §1.2.1）；同一 ChangeSet 内对同一文件的多次 Patch 基于内存暂存态顺序叠加，不会互相触发 `stale`；
   - 人类执行 `Accept` 时，内核核对所有涉及文件及配对 Sidecar 的当前磁盘 SHA-256（或 `"absent"` 不存在性）与记录值，若有外部冲突则标记为 `stale` 并拒绝盲目覆盖；
   - **崩溃可恢复的整单提交**：多文件替换采用“PREPARE → COMMIT → FINALIZE → RECOVERY”提交日志协议（`(数据文件, 配对 .meta.json)` 作为耦合原子对一并快照、重命名与回滚），崩溃后自动回滚或前滚；所有写路径（含 `raben snapshot restore`，恢复上游 CSV 时查询 `formula-deps.json` 同步提示/级联重算下游表）持有工作区建议锁（耗时的快照与临时文件写入在锁外预计算，锁内只做复核与 rename），ChangeSet 追加采用 `rev` 乐观并发（[ADR-0006](./adr.md#adr-0006)）；
   - **章节级前置条件**：`md_get_outline` 返回每节经 `\r\n → \n` 跨平台归一化的 `section_sha`，`md_propose_patch` 可携带 `expected_section_sha` 并返回更新后的 `outline_delta`，防止章节 ID 漂移并消除多步补丁额外往返。
4. **二进制与编译产物暂存（Staged Blobs）**：
   - 在 `review` 模式下，`office_convert` 与 `deck_build_and_export` 生成的新文件（`.html` / `.pdf` / `.xlsx` / `.docx`）先写入 `.raben/changesets/<id>/blobs/<op_id>` 并在 ChangeSet 中记录目标路径与摘要（预览图/大小/元数据）；点击 `Accept` 后再原子移动至目标路径，确保审批前工作区目录绝对干净。

---

## 8. CLI 与 MCP 接口规范（CLI & MCP Specification）

### 8.1 CLI 命令设计（单二进制 `raben`）
```bash
raben --schema [subcommand]                           # 导出与 MCP ToolRegistry 同源的 CLI JSON Schema 与 27 错误码 + 7 警告码字典
raben init [workspace_dir] [--agent-skill]            # 初始化 .raben/，可选生成零配置 .mcp.json (--write-mode review) 与 Agent SKILL.md
raben trust add|remove|list [workspace_dir] [--allow-mount <alias>=<abs_path>]  # 管理本机 Workspace Trust 清单与外部只读 [mounts] 授权
raben check [workspace_dir] [--strict] [--json]       # CI Linter：校验全工作区 data-raben-cite 血缘过期（LF 归一化）、公式错误与断链
raben open [workspace_dir]                            # 启动桌面工作台打开目录
raben mcp [--workspace .] [--write-mode review|auto|readonly] [--http 127.0.0.1:port]   # auto 强制要求已载入 trusted_workspaces.json

# Markdown (Doc)
raben md outline <file.md> [--changeset <id>] [--json]
raben md read <file.md> --section <section_id> [--changeset <id>]
raben md patch <file.md> --section <section_id> --file <new.md> [--stage] [--changeset <id>]

# CSV (Sheet)
raben csv profile <file.csv> [--sample 5] [--changeset <id>] [--json]
raben csv query <file.csv> --sql "SELECT ..." [--param key=val ...] [--limit 100] [--changeset <id>] [--format json|md|csv]
raben csv recalc <file.csv> [--volatile] [--stage] [--changeset <id>]   # 触发跨表级联重算；--volatile 显式刷新 TODAY()/NOW()

# Format Interop (Phase 1: xlsx -> csv; Phase 1.5: xlsx <-> csv with formula quarantine; Phase 2.1+: docx <-> md)
raben convert <in_file> -o <out_file> [--sheet <name>] [--stage] [--changeset <id>]

# HTML / Delivery (Deck)
raben html tree <file.html> [--max-depth 4] [--changeset <id>]
raben deck build <report.md> -o <out.html> [--mode report|slides] [--theme <theme-id>] [--layout <layout-id>] [--param key=val ...] [--reproducible] [--stage] [--changeset <id>]
#   --theme : 8 套官方主题 ID 之一（black-thangka | lapis-sand | pearl-mist | plateau-sun | azure-dusk | jade-tea | crimson-ivory | sage-oak）或 Pro ThemeProvider 注入的主题
#   --layout: Deck 预设版式默认值（cover | two-column | media-split | kpi-grid | chart-focus | closing），与主题正交
#   --param : 覆盖 Frontmatter params 默认值，经 AST 类型化标量绑定传入 raben-view / 内联 SQL
#   --reproducible : 确定性交付编译（亦响应 SOURCE_DATE_EPOCH），内容派生 CSP nonce + 固定时间戳
raben deck build <report.md> -o <out.html> ... [--allow-scripts]   # 默认净化脚本/SVG/外链 CSS url() 并写入 CSP（契约 03 §1.6）
raben deck export-pdf <in.html|in.md> -o <out.pdf> [--param key=val ...] [--reproducible] [--strict] [--allow-scripts] [--stage] [--changeset <id>]   # Deck PDF 默认预净化 + data: 内联 + Chromium 进程断网；Doc/Sheet 走 TypstWorld 沙箱

# Review & Snapshots
raben changeset list | show <id> | accept <id> | reject <id>
raben snapshot list [path] | restore <snapshot_id> [--cascade-recalc]
```

### 8.2 MCP Server 精简工具集（17 个语义级 Tools + 2 个 Resources + 3 个动态 Resource Templates）

| 分类 | Tool 名称 | 写权限 | 核心职责与省 Token 设计 |
|---|---|---|---|
| **工作区 (4)** | `workspace_list_files` | 只读 | 列出工作区及已授权 `@alias/` 只读挂载内的 `.md` / `.csv` / `.html` / `.xlsx` / `.docx` 及其大小/修改时间 |
| | `workspace_search` | 只读 | 全文与 CSV 列名快速跨文件搜索，返回命中片段与行号 |
| | `workspace_list_snapshots` | 只读 | 查看文件历史快照列表（含配对 `meta_blake3`），支持审计回溯 |
| | `workspace_propose_file` | 写入* | 新建或整体替换业务文本文件（新建时 `base_hashes` 记录 `"absent"` 防 TOCTOU；无条件禁止触碰 `.git/**`、`.raben/**`、`.mcp.json` 等控制路径） |
| **Doc / MD (3)** | `md_get_outline` | 只读 | 返回标题层级、`section_id`、LF 归一化 `section_sha`、字数与估算 Token（含 `@frontmatter` / `@preamble` 特殊节点，支持 `changeset_id`） |
| | `md_read_section` | 只读 | 仅读取指定 `section_id` 原文（支持 `changeset_id`） |
| | `md_propose_patch` | 写入* | 针对指定 `section_id` 替换/插入内容并返回 `outline_delta`（支持追加至指定 `changeset_id`） |
| **Sheet / CSV (4)** | `csv_profile` | 只读 | Polars 返回总行数、列类型、空值率、数值分位数、Sidecar 单元格公式摘要及样本行（受 `[privacy]` Zero-PII 零样本/列掩码策略保护，支持 `changeset_id`） |
| | `csv_query_sql` | 只读 | 只读 Polars SQL 查询（AST 白名单 + `$param` 类型化标量绑定 + 无条件 `CROSS JOIN` 防 OOM），强制返回行数上限与截断提示（支持 `changeset_id`） |
| | `csv_propose_transform` | 写入* | 提交筛选/清洗/派生列/聚合或单元格公式（支持 Sidecar `cell_formulas`/派生列、可选 `recalculate_volatile` 与同事务跨表级联重算 `csv_cascade_recalc`，支持 `changeset_id`） |
| | `office_convert` | 写入* | Phase 1：`.xlsx → .csv`；Phase 1.5：含公式往返与外链/DDE 公式隔离；Phase 2.1+：纯 Rust `.docx ↔ .md`（支持 `changeset_id`） |
| **Deck / HTML (4)** | `html_inspect_dom` | 只读 | 返回简化语义 DOM 树，突出 `data-raben-block` 节点与摘要（支持 `changeset_id`） |
| | `html_propose_patch` | 写入* | 按 `data-raben-block` 或 CSS Selector 局部更新 HTML（支持 `changeset_id`） |
| | `deck_build_and_export` | 写入* | 编译 `MD + CSV` 生成离线 `.html` 报告/Slides（支持 `params` / `reproducible`，注入 `data-raben-cite` 数字血缘与 SVG `<title>/<desc>`）或经沙箱导出 `.pdf`（支持 `changeset_id`） |
| | `deck_render_preview` | 只读 | 渲染 Doc/Sheet（纯 Rust `typst-svg`）或 Deck（零脚本清洗 SVG）单页预览，供多模态 Agent 提交前自检版面溢出（已实装，只读工具 `9 → 10`） |
| **审阅 (2)** | `changeset_get_status` | 只读 | 查询 ChangeSet 当前状态（`pending` / `accepted` / `rejected` / `stale` / `expired` / `superseded`）、`rev`、失效产物及全部 op 摘要 |
| | `changeset_discard` | 写入* | Agent 撤回自己创建的 `pending` ChangeSet（`actor` 校验防误操作，非安全边界）；Accept 永远只属于人类 |

> `*` 写入工具受 `--write-mode`、Workspace Trust（`raben mcp` 强制核验 `trusted_workspaces.json`）与受保护控制路径写入黑名单（`.git/**`、`.raben/**`、`.mcp.json` 等，契约 01 §1.2）严格管控：`readonly` 模式下不注册；`review` 模式下只落入 Staging ChangeSet（含 `blobs/`）；外部 `workspace.toml` `[mounts]` 须获本机显式挂载授权，MCP `roots/list` 拒绝敏感系统/凭据目录且全部挂载点严格只读（契约 01 §1.3）。Phase 2.0 另预留可选只读工具 `deck_render_preview` 供多模态 Agent 对复杂幻灯片/长表做版面溢出视觉自检（契约 02 §2.1）。
> **标准错误与告警码**：共 **27 个结构化错误码 + 7 个警告码**（含 `ERR_TYPST_SANDBOX_VIOLATION`、`ERR_CHANGESET_DEPENDENT_STALE`、`W_UNTRUSTED_AUTO_POLICY_DOWNGRADED`、`W_UNTRUSTED_MOUNT_IGNORED`、`W_FORMULA_DEPENDENT_STALE` 与 `W_RAW_HTML_DEGRADED`，契约 02 §3；可通过 `raben --schema` 机器自省导出）。
> **MCP Resources 与 3 个动态资源模板**：静态资源 `raben://workspace/tree`、`raben://changesets/pending`（支持订阅）；动态模板 `raben://doc/{+path}/outline`、`raben://sheet/{+path}/profile`（RFC 6570，支持 `@` 零 Tool Call 挂载上下文并受 `[privacy]` Zero-PII 策略保护）以及 `raben://changeset/{id}/preview/{op_id}`（`mimeType: "text/html"`，无条件执行脚本剥离与 `default-src 'none'` CSP，供支持 MCP Apps / 富预览的宿主在聊天窗口安全渲染 HTML 暂存交付物）；长任务支持 `notifications/progress` 与 `notifications/cancelled`。
> **协议版本**：完整功能要求 MCP 规范 `2025-06-18` 或更新，低版本客户端按规范协商降级（契约 02 §2.1.1）。
> **HTTP 安全约束**：Streamable HTTP 模式强制仅绑定 `127.0.0.1` / `::1`，校验非空 Bearer Token，并**校验 `Origin` 与 `Host` 头**以防 DNS rebinding。
> **SQL 沙箱与类型化参数**：`csv_query_sql`、`raben-view` 与 Sidecar 图表 SQL 一律经 AST 白名单——只允许只读查询与已注册表名，`$param` 占位符仅限 AST 标量字面量绑定，**禁止 `read_csv()` 等全部表函数及无条件 `CROSS JOIN`**，引擎永不接触路径字符串（[ADR-0010](./adr.md#adr-0010)）。

---

## 9. 桌面端 UI 骨架与藏式黑唐卡视觉体系（Desktop UI Blueprint）

借鉴 **LibreOffice 的清晰专业骨架**，采用 **高密度极简风格 + 藏式黑唐卡色彩系统**。

### 9.1 界面布局线框
```text
┌──────────────────────────────────────────────────────────────────────────────┐
│ Native Menu Bar: File  Edit  View  Data  Delivery  Agent  Help               │
├──────────────────────────────────────────────────────────────────────────────┤
│ [渡鸦Logo]  Compact Contextual Toolbar (随 Doc/Sheet/Deck 自动切换高频动作)    │
├──────────────────────────────────────────────────────────────────────────────┤
│ Sheet 模式附加条: [B10 ▼] [ fx  =SUM(B2:B9)                         ] [✓][×] │
├─────────────────┬────────────────────────────────────┬───────────────────────┤
│ Workspace Tree  │ [Start] [report.md ●] [sales.csv]  │ [Inspector | Review]  │
│ (Slides 模式切换 │ ────────────────────────────────── │ ───────────────────── │
│  Slide Sorter   │ ⚡ Pending ChangeSet cs_01JFK (3ops)│ Pending ChangeSets:   │
│  缩略图拖拽排序) │   [View Diff] [Accept] [Reject]    │  • cs_01JFK (3 ops)   │
│ ─────────────── │ ────────────────────────────────── │    ↳ sales.csv (+fx)  │
│ ▸ data/         │   Main Editor / Canvas / Preview   │    ↳ report.md (h2)   │
│   ▪ sales.csv   │   • Doc: Source/Split/Visual/A4页  │    ↳ q4.html (blob)   │
│ ▪ report.md     │     Mermaid · KaTeX · 批注评论     │ ───────────────────── │
│ ▸ deck/         │   • Sheet: 60fps+ Canvas Grid +    │ Format / Column Stats │
│   ▪ q4.html     │     1M-Row Edit · 公式栏 · 筛选冻结│ Comments / Block Props│
│ ─────────────── │   • Deck: Slide Sorter + Split Code│ Speaker Notes (Slides)│
│ Outline /Schema │     沙箱预览 + F5全屏/S双屏演讲者  │ (Phase 2.5: +AI Chat) │
├─────────────────┴────────────────────────────────────┴───────────────────────┤
│ ● Sheet (.csv) | 1,240,500×18 (3 unsaved) | Sel: SUM 4.86M · AVG 1.62M · n=3 │
└──────────────────────────────────────────────────────────────────────────────┘
```

### 9.2 视觉设计 Token（8 套官方主题 · Token v1.4.1，CI 门禁校验）
完整色值、语义变量与 6 色图表序列定义于 [`assets/themes/tokens.json`](../assets/themes/tokens.json)（唯一数据源）与生成物 [`assets/themes/tokens.css`](../assets/themes/tokens.css)：

- **默认暗色**：`black-thangka`（**☾ 曜石唐卡** · 曜石黑 `#0F1012` + 藏式鎏金 `#D4A24C` + 青金/绿松石/朱砂三色格式标）
- **默认浅色**：`lapis-sand`（**藏蓝暖沙** · 深藏蓝 `#00427C` + 暖沙米 `#F3E7DC`/`#FBF8F4` + 珊瑚橘 `#F08160`）
- **其他 6 套官方主题**：`pearl-mist`（珍珠雪雾 · Free）、`plateau-sun`（晴空暖阳 · Pro）、`azure-dusk`（青岚旧影 · Pro）、`jade-tea`（松石茶白 · Pro）、`crimson-ivory`（绛红象牙 · Pro）、`sage-oak`（艾青黑橡 · Pro）


> **可访问性门禁（[ADR-0009](./adr.md#adr-0009)）**：`--rf-accent` / `--rf-fmt-*` / `--rf-chart-*` 仅用于填充、圆点、图标或图形，**严禁用于正文文字 `color`（含动态 JS `var(${...})` 插值）、SVG `<text fill>` 或活跃无底色控件边框**；强调色文字使用 `--rf-accent-text`（在三种表面及 `--rf-accent-soft` 胶囊底上均 ≥ 4.5:1），选中胶囊内主/次文字在 `--rf-accent-soft` 上均 ≥ 4.5:1，涨跌语义色 `--rf-diff-add-fg` / `--rf-diff-del-fg` 在三种表面上均 ≥ 4.5:1，活跃无底色控件边框使用 `--rf-accent-text`（或搭配 `--rf-accent-soft` 底色），填充上的文字使用 `--rf-on-accent`；打印纸面 `--rf-paper-*` 纳入 SSOT 并校验 `≥ 4.5:1`，暗色主题在 `Page A4` / `Ink-Saver` / Typst PDF 浅色纸面输出时将图表与语义涨跌表格自动重映射至 `lapis-sand`（图形 `≥ 3.0:1`、文本 `≥ 4.5:1`）；控件边界使用 `--rf-border-control`（≥ 3:1）；6 色图表序列两两 CIE76 ΔE ≥ 10，红 / 绿色弱模拟下 ≥ 8。`scripts/build_tokens.py` 从 `tokens.json` 生成 CSS（同时输出 `:root[data-theme]` 与 `[data-rf-theme]`）/ Typst 并同步原型 HTML 中的主题块，`scripts/check_contrast.py` 在 CI 中强制校验（每套主题 **64 项**共 512 项 + 原型动态/静态非文本色、`<12px` 字号与 WAI-ARIA `tablist/tab`/`dialog` 静态扫描）。

### 9.3 官方品牌标识（已更新为 Live Sage Suite · 商标保留）
官方主标锁定为 **05 · Live Sage Suite**（`#1C221D` + `#7CA082` + `#4F7559` · Unified Suite：浅暖白 Mac 原生圆角底板托起深森炭文件夹口袋，内含米白 Doc 折角页、鼠尾草绿 Sheet 网格与松针绿 Deck 幻灯片，右上角配 AI 四角星），受品牌与商标版权保护（详见根 [`NOTICE`](../NOTICE) 与 [`assets/branding/README.md`](../assets/branding/README.md)）：

- **母版与桌面图标**：`assets/branding/master/rabenfolio-live-sage-suite-master.png`（旧版 `rabenfolio-obsidian-crystal-master.jpg` 保留归档）、`assets/branding/icons/`（透明圆角 PNG 16–1024px；macOS HIG `icon-macos-1024.png` 与 `.icns`；Windows 6 分辨率 `.ico`）
- **矢量徽标与全转曲字标（全局 `<defs>` ID 命名空间隔离）**：`assets/branding/svg/`（`logo-mark.svg` 带底板全彩矢量 `rfMark-*`、`logo-glyph.svg` 无底板透明全彩徽标 `rfGlyph-*`、`logo-mono.svg` `currentColor` 单色剪影、`wordmark-dark.svg` `wmDark*` / `wordmark-light.svg` `wmLight*` 闭合 `<path>` 全转曲横版字标，零本地字体依赖、同页 React 内联零 ID 冲突，由 `scripts/check_doc_links.py` CI 强制守护）


> **品牌与主题色彩的关系**：Logo 的紫 → 靛 → 冰蓝棱光是**品牌标识色**，只出现在 Logo、启动画面与营销物料中；8 套主题色是**界面功能色**。两者不互相取色：界面中不使用棱光渐变，Logo 也不随主题变色（单色场景统一使用 `logo-mono.svg` + `currentColor`）。默认暗色主题 `black-thangka` 的鎏金强调色与 Logo 冷色棱光形成冷暖补色关系，作为官方组合。

### 9.4 桌面端 UI 视觉定稿（UI 蓝图 v1.5）
Start Center（含一键 MCP 宿主注册）、Doc（类 Word，含 `data-raben-cite` 数字血缘一键跳源表与暗色主题 A4 纸面图表/表格自动映射）、Sheet（类 Excel 百万行，含外部漂移三动作横幅）、Deck（类 PPT）、MCP ChangeSet Diff 审阅弹窗（含安全审计条、大表结构化 Diff 规范与局部拆包过期阻断）、Brand Kit Pro 软门禁预览弹窗、F5 全屏/双屏演讲放映（演讲者控台固定暗色工作室外壳 `black-thangka`、幻灯片画布跟随文档主题、完整 `role="dialog"` 焦点陷阱）与三格式统一打印预览（含暗色图表浅纸自动映射与完整 WAI-ARIA `dialog` 焦点陷阱）的视觉骨架及 8 套主题高对比度/无障碍适配已全部锁定：

- **桌面端 UI 蓝图与原型**：维护于内部主仓 `docs/design-system.md` 与 `docs/prototypes/desktop-ui-preview.html`。

---

## 10. 分阶段交付与商业化分层（Roadmap & Free vs Pro Boundary）

> **资源假设**：以下工期按 **2 名全职工程师（Rust 内核 1 名、前端 / Tauri 1 名）+ 0.5 名设计** 估算，不含节假日与招聘时间。人力不同时按比例调整，并在每个阶段的出口评审中复核。排期决策见 [ADR-0007](./adr.md#adr-0007)。

| 阶段 | 周期 | 核心范围 | 出口标准 |
|---|---|---|---|
| **Phase 0 · Spike** | 2 周 | S1 分析引擎双层体积包络 / Linux `musl` 分配器性能 / 欧洲 `;`+`1.234,56` 整格正则解析与 `$param` AST 绑定、S2 Canvas 帧率、S3 打印一致性（含无浏览器 Mermaid、公式、跨引擎指令、`TypstWorld` 沙箱与藏文 Slug）、S4 公式语义与跨表级联/易失冻结（[Spike 计划](#phase-0-spike)） | 4 份报告提交；ADR-0003/0004/0005/0008 状态更新 |
| **Phase 1 · 开源 MCP 引擎** | 6 周 | 路径沙箱与受保护控制路径写入黑名单、受信任只读参考挂载（`[mounts]` / MCP `roots`）、Workspace Trust（`raben mcp` 强制核验 `trusted_workspaces.json`）、`[privacy]` Zero-PII 零样本脱敏画像、`CRLF/LF` 双层哈希、MD 大纲 / 读 / Patch（含 `outline_delta`）、CSV 画像与只读 SQL（AST 沙箱 + `$param` 绑定 + `CROSS JOIN` 拦截）、`csv_propose_transform`、ChangeSet（提交日志 + 锁 + `(文件, Sidecar)` 原子配对 + `"absent"` 哨兵）、快照、16 个 MCP 工具 + 3 个动态资源模板、`raben --schema` + `raben init --agent-skill` + CLI、`.xlsx → .csv`（仅值） | CI 自动镜像至开源仓（含 `LICENSE-MIT` / `LICENSE-APACHE` / `NOTICE` 与只读 `assets/branding/`）并 `cargo check --locked` 通过；MCP Registry 上架；≥ 3 个主流 Agent 宿主端到端验证 |
| **Phase 1.5 · 交付管线** | 6 周 | 公式引擎（21 函数 + `formula-deps.json` 跨表级联重算 + 易失函数冻结）、`.xlsx ↔ .csv` 含公式（带 URL/UNC/DDE 公式隔离与 `write_string` 防注入）、MD+CSV→HTML（`raben-view` SVG `<title>/<desc>` + LF 归一化 `data-raben-cite` 数字血缘 + `--reproducible` 确定性构建）、`raben check --strict` CI Linter、Typst PDF（**含 `TypstWorld` 沙箱、暗色图表浅纸映射、藏文字体内嵌、音节断行、PDF 文本层**）、**页眉页脚原语 + 单 Logo**、HTML/SVG/CSS 与 `deck export-pdf` 预净化（含沙箱内 `data:` 内联 + Chromium `--host-resolver-rules` 断网）、Deck 放映运行时、IPC | 样例报告三平台一致导出 |
| **Phase 2.0 · 桌面审阅器（商业首版）** | 12 周 | Tauri 壳（独立 Cargo Workspace；macOS Universal Hardened Runtime、Windows x64/ARM64、Linux x64 AppImage/Flatpak；平台安全持久路径随包 `raben` CLI 与一键 MCP 宿主注册）、Start Center、ChangeSet Diff 审阅（含大表结构化 Diff）、三格式预览 + 轻编辑（CodeMirror 源码编辑、Sheet 单元格编辑与公式栏）、打印预览、主题、**Brand Kit（Pro）**、License（含 `RABEN_BUILD_RELEASED_AT`）、自动更新（Flatpak 禁用内置更新器）、**藏文内容编辑与排版**、首批 3 种界面语言（en / zh-CN / es） | 付费转化验证 |
| **Phase 2.1+ · 编辑器深化** | 按反馈迭代 | TipTap 可视编辑、批注（W3C `TextQuoteSelector`）、Sheet 冻结 / 筛选 / 条件格式 / 40+ 函数、Slide Sorter、演讲者视图、DOCX、其余 7 种界面语言、Linux ARM64、批量交付流水线（Pro，基于 `params:` / `$param`）、透视表（Pro，需单独规格） | 按留存与付费数据排序 |

§5 中各能力标注的阶段与上表一致；未标注阶段的能力默认随所属视图在 Phase 2.0 交付。

### Phase 1 + 1.5：无头开源引擎（零 GUI 即可交付价值）
- 完成 `raben-core`（Staged Overlay VFS、Workspace Trust、受保护控制路径写入黑名单、受信任只读 `[mounts]` 与 Zero-PII 脱敏画像、Polars 分析、纯 Rust A1 公式解析与稀疏 DAG 求值核心 + 跨表反向依赖级联重算、comrak 章节引擎、`.xlsx ↔ .csv` 含公式互通与外链隔离、`MD+CSV → HTML/PDF` 单向离线/可复现编译含 `data-raben-cite` 数字血缘 / `$param` 类型化参数 / `TypstWorld` 沙箱 / Mermaid / KaTeX / 放映运行时原语与页眉页脚原语、Snapshot / ChangeSet）、`raben-cli`（含 `raben --schema` 机器自省）、`raben-mcp`、`raben-ipc`；
- 私有 Monorepo 保持为唯一事实源（根 `Cargo.toml`/`Cargo.lock` 100% 纯开源且 `exclude` 剔除 `crates.io` 商标目录），由 CI 自动单向镜像同步 `crates/raben-*`、只读展示目录 `assets/branding/`、`LICENSE-MIT`、`LICENSE-APACHE`、`NOTICE` 发布至公开开源仓库（`MIT OR Apache-2.0`）、crates.io、Homebrew 与 MCP Registry，冷启动开发者与 Agent 用户（契约 04 §1.1）。

### Phase 2.0：Tauri v2 桌面审阅器（商业首版）
- 类 LibreOffice 极简桌面壳（Start Center 含三平台持久路径一键 MCP 宿主注册、多 Tab、原生菜单、8 套官方主题）；
- **ChangeSet 审阅**：IPC 实时推送 Pending ChangeSet、可视化 Diff（含百万行大表结构化 Diff 视图）、暂存产物（HTML / PDF）预览与溯源链、主动内容与零宽字符高亮、局部拆包跨表过期阻断；
- **三格式预览 + 轻编辑**：Doc 源码 / 分屏预览（Mermaid、KaTeX、`data-raben-cite` 数字血缘点击跳源表）；Sheet `SheetEditOverlay` 百万行单元格编辑、撤销重做、公式栏、选区聚合、流式原子写回、Canvas 虚拟网格（60fps 保底）；Deck 分屏源码 + 沙箱预览 + Click-to-Inspect + 全屏放映；
- **统一打印预览（`Ctrl/Cmd + P`，§5.5）**：Doc Flow / Page 双视图；Sheet 横向一页宽、重复表头、大表防误打护栏；Deck 整页 / 讲义拼版 / 省墨打印（暗色图表自动映射浅纸色板）；
- **Brand Kit（Pro）**：品牌档案、品牌主色适配、封面模板、法务页脚、Logo 水印，一键套用到三种格式（[ADR-0011](./adr.md#adr-0011)）；
- **藏文内容一等支持**：任何界面语言下均可编辑、排版、打印、导出藏文文本与表格（系统藏文输入法、自适应行高、`bo` 排序、PDF 可复制文本层），界面翻译后续补充（[ADR-0012](./adr.md#adr-0012)）。

### Phase 2.1+：编辑器深化（按反馈排序）
- Doc：TipTap 可视编辑、中文 IME 打磨、GFM 表格可视编辑、全文查找替换、非侵入式批注；
- Sheet：40+ 函数、填充柄、冻结窗格、自动筛选与多列排序、条件格式、Excel 剪贴板互通；
- Deck：Slide Sorter 与预设版式页、演讲者备注与 `S` 双屏演讲者视图、高清 PNG 导出；
- 纯 Rust `.docx ↔ .md`（含藏文复杂文种设置）；其余 7 种界面语言；批量交付流水线与透视表（Pro）。
- 藏文界面翻译：后续按资源补充，不设固定排期。

### Free vs Pro 边界（已拍板）
- **Free（开源 Core + 免费基础桌面端）**：完整 CLI / MCP；**单文件 HTML / PDF / XLSX / DOCX 导出完全免费且无强制水印**；页眉页脚原语与单 Logo；基础文字水印；本地三格式查看与编辑（含百万行表格、基础公式、Mermaid / KaTeX、全屏放映）；MCP 变更集 Diff 审阅；3 套 Free 主题（`black-thangka`、`lapis-sand`、`pearl-mist`）。
- **Pro（`$79` 含 1 年更新、永久回退买断 / `$10/月`）**：
  - **Phase 2.0 起**：5 套 Pro 主题；**Brand Kit**（多套品牌档案、品牌主色自动适配、封面模板、法务页脚、Logo 斜纹水印、三格式一键套用）。
  - **Phase 2.1+**：桌面端批量交付流水线（多报告 / 多数据一键成套输出，可选品牌档案）；百万行 CSV 可视化透视表与交互图表构建器（需单独规格）；自定义交付模板与工作流管理。
- **Commercial License（`$60/人/年`）**：2 人以上商业公司 / 组织使用授权（基于诚信，不做在线核验）。
- **更新与授权期限**：更新期过后发布的新版本只提示、不自动安装，编译期嵌入 `RABEN_BUILD_RELEASED_AT` 常量且历史版本安装包长期可下载，保证“永久回退”可兑现（契约 03 §4.2.1）。

### Phase 2.5（桌面版发布后 +3~4 周）：内置 BYOK / 本地模型 AI 侧栏
- 在右侧栏新增多步 Tool-Calling AI Agent 面板，支持 **OpenAI-compatible / Anthropic / Ollama** 协议，API Key 存于操作系统 Keychain，直接复用 `raben-core` 的 `ToolRegistry` 与 `ChangeSet` 审阅机制。
- **分级**：BYOK / 本地模型自由对话归 **Free**；可复用的多步 **自定义 AI 交付工作流模板** 归 **Pro**。

### Phase 3（PMF 验证后）：云端增值与移动端
- 上线 **RabenFolio Publish**（HTML 交互报告一键加密/限期分享）与 **RabenFolio Sync**；
- 视用户反馈决定打包 Tauri v2 Mobile 伴侣端，或复用 `raben-core` 挂载 Flutter 旗舰移动壳。

---

## 11. 已固定约束 vs 留给实现者的自由度（Constraints & Builder Freedom）

### 11.1 已固定约束（变更须提交新 ADR；标 🧪 者待 Phase 0 Spike 验证）
- 内核语言 **Rust**，桌面端 **Tauri v2**，内核零 GUI 依赖且不掺杂商业 License / 水印逻辑；Pro 能力（主题、批量交付、Brand Kit）只能经 Trait 由 `apps/desktop` 注入；研发全周期保持**私有 Monorepo 双 Cargo Workspace（根 `Cargo.toml`/`Cargo.lock` 100% 纯开源 `crates/*` 且 `exclude = ["../../assets/branding/**"]`，桌面端 `apps/desktop/src-tauri/` 独立 Workspace）+ CI 自动单向开源镜像（含 `LICENSE-MIT` / `LICENSE-APACHE` / `NOTICE` 个人版权与方案 1 `assets/branding/` 源码仓只读镜像、商标保留）**（契约 04 §1.1）。
- **前端工程栈（Accepted）**：`React 19 + TypeScript + Tailwind v4 + Zustand + TipTap/ProseMirror + CodeMirror 6 + 定制 HTML5 Canvas 虚拟网格`。
- CSV 分析基于 **Polars**（ADR-0003，经 `AnalysisEngine` Trait 隔离；严禁伞包 `polars` 与 `polars-stream`，所有 SQL 经 AST 白名单沙箱、`$param` 仅限类型化标量绑定并拦截无条件 `CROSS JOIN`；支持欧洲 `;` + 整格匹配 `^[+-]?\d{1,3}(\.\d{3})+(,\d+)?$` 千分位小数标准化），Release 构建强制 `opt-level = "z"` + `lto = "fat"` + `codegen-units = 1` + `strip = true`（Linux `musl` 静态目标显式启用 `mimalloc`，四合一实测 `49.91 MB`），遵循双层体积包络（CLI `≤ 35 MB` 拉伸 / `≤ 55 MB` 上限；Desktop `≤ 25 MB` 拉伸 / `≤ 32 MB` 上限，契约 03 §2.2）；交互编辑基于 `raben-core` 内的 **`SheetEditOverlay` 稀疏覆盖层（`>100k` 单元格自动提升为 Polars `ColumnTransformLayer`）+ 流式原子写回**；Markdown 解析基于 **comrak**；XLSX 互转基于 **calamine / rust_xlsxwriter**；Phase 2.1+ DOCX 互转为纯 Rust 实现。
- **CSV 公式纯净性、`CRLF/LF` 双层哈希、`.xlsx` 外链隔离、跨表级联、易失冻结与漂移不变式**：磁盘 `.csv` 始终存储**求值后的真实结果值**并保留已有文件编码、BOM、分隔符与换行符风格 `line_ending`（`lf` | `crlf`，新建默认无 BOM UTF-8 + `lf`）；本机并发锁用原始字节 SHA-256，跨机可提交语义指纹（`data-raben-cite` / `section_sha`）统一用 `\r\n → \n` 归一化 UTF-8 SHA-256；导入 `.xlsx` 时 URL/UNC/DDE/`WEBSERVICE` 等非白名单公式一律隔离至 `disabled_formulas`（附 `W_ACTIVE_CONTENT`），导出 `.xlsx` 时非公式的 `=+-@` 普通文本强制走 `write_string`；跨 CSV 引用经本地 `formula-deps.json` 在同一保存/ChangeSet 事务内按拓扑序级联重算（`snapshot restore` 同步检测并提示重算下游表）；`TODAY()` / `NOW()` 在普通打开或重建缓存时一律冻结为磁盘既有结果值（零 Git diff）；多 Sheet `.xlsx` 展开至 `<stem>.sheets/` 并重写跨表公式；外部改动触发漂移提示，绝不静默覆盖磁盘数据。
- **按需离线内联、可复现编译与纯 Rust SVG 图表不变式**：普通无图 / 无公式文档保持 `<30KB`；仅在文档使用 Mermaid / KaTeX / Slides 时按需内联离线运行时与字体子集（零运行时 CDN）；支持 `SOURCE_DATE_EPOCH` / `--reproducible` 逐字节确定性编译（`BLAKE3` 内容派生 CSP `nonce` + 固定时间戳）；`raben-view` 与 `{{raben: ...}}` 由纯 Rust 生成适配 `--rf-chart-1..6` 的矢量 SVG（暗色主题在 `Page A4` / `Ink-Saver` / Typst PDF 浅纸输出时自动将图表与语义涨跌表格重映射至 `lapis-sand` 色板，内置 `<title>`/`<desc>` 读屏与免 OCR 语义 + 线型冗余）并注入 `data-raben-cite` 可验证数字血缘。
- **导出产物与 PDF 沙箱安全不变式**：分享出去的单文件 HTML、`raben://changeset/{id}/preview/{op_id}` 实时预览（无条件剥离脚本）以及 `deck export-pdf` 渲染前的外部 `.html` 默认净化文档内 `<script>`、内联 `<svg>`（`<foreignObject>` / `on*=` / 外链 `href`）及 CSS 外链 `url()` 信标，将沙箱内合法相对图片/字体内联为 `data:` URI，写入 `default-src 'none'` CSP `<meta>` 且零外链，无头 Chromium 叠加 `--block-new-web-contents --host-resolver-rules="MAP * ~NOTFOUND , EXCLUDE 127.0.0.1"` 进程级断网；`TypstWorld` 强制复用工作区路径沙箱、全量标记字符转义并限制 `15 s` / `2,000` 页硬上限（`ERR_TYPST_SANDBOX_VIOLATION`）；放行脚本必须显式开关并在产物中留下标记（契约 03 §1.4 / §1.4.1 / §1.6）。
- **全球 11 语言与藏文（`bo`）排版字体保障**：支持 `zh-CN`、`zh-TW`、`en`、`bo`、`ja`、`ko`、`es`、`fr`、`de`、`pt`、`ru`；CLI 与桌面安装包内嵌完整藏文区段字体（其余 10 语种复用 OS 原生字体），并为藏文自动放大行高（`1.7` / 表格按字体度量且 ≥ `32px`）；Markdown Slug 显式保留 `\p{L}\p{M}\p{N}`（防止藏文元音/下加字组合标记被正则剥离）；MCP 工具名与错误码保持英文稳定不变。
- **藏文内容不变式（[ADR-0012](./adr.md#adr-0012)）**：藏文内容支持由文本本身触发、与界面语言无关；正文绝不做正规化改写（NFC 仅用于索引侧）；导出 PDF 的藏文必须可正确复制与搜索。
- **统一打印与页面纯净性不变式（🧪 ADR-0004）**：Doc / Sheet 的打印预览、实体打印与矢量 PDF 共享内嵌 Typst 引擎的同一输出（预览即产物，三平台一致）；局部横向插页使用跨引擎 `<!-- page: landscape -->` / `<!-- page: portrait -->` 指令，超白名单原始内联 HTML 显式告警 `W_RAW_HTML_DEGRADED`；Deck 走浏览器引擎；无浏览器时 PDF 中的 Mermaid 以占位框降级、公式以 SVG 回退，绝不静默丢失内容；页面与打印配置存于 MD Frontmatter `page:` / Sheet Sidecar `print_page:` / HTML `@page`，绝不污染 `.csv` 纯数据正文。
- `.md` / `.csv` / `.html` 在磁盘保持纯净；`.raben/` 按 ADR-0002 拆分：`meta/`（仅声明性语义，不含易变字段；`.comments.json` 锚点对齐 W3C `TextQuoteSelector`）与 `workspace.toml` 随项目提交，快照（BLAKE3 + FastCDC + zstd + `(文件, Sidecar)` 原子配对 + LRU 清理）、ChangeSet、恢复草稿、锁与缓存为本地私有并由自动生成的 `.raben/.gitignore` 排除；绝不向用户 `.git` 写入 commit。
- MCP 写操作默认 `review` 模式（受 Workspace Trust 守护），支持 `changeset_id` 多步分组、Staged Overlay 读己所写、Staged Blobs 产物暂存、默认整单原子 Accept（支持显式剔除文件拆单，若导致下游跨表产物过期则拦截提示；大表切换结构化 Diff 视图）与 SHA-256 + `"absent"` 哨兵冲突保护（`.md` 非重叠章节支持一键 Rebase）；用户 HTML 预览严格隔离 Tauri 特权。
- **崩溃一致性与并发不变式（ADR-0006）**：Accept 采用提交日志四阶段协议并将 `(数据文件, 配对 .meta.json)` 作为耦合原子对校验与重命名，崩溃后自动回滚或前滚；所有写路径（含 `snapshot restore`）持工作区建议锁且持锁时间最小化，ChangeSet 追加采用 `rev` 乐观并发；Overlay 物化缓存有容量上限。
- **安全不变式（ADR-0010）**：对于 `raben mcp` 服务进程，无论 `auto` 来自 `workspace.toml` 还是命令行 `--write-mode auto`（如项目 `.mcp.json`），未经本机私有 `trusted_workspaces.json` 授权一律强制降级 `review`；外部 `workspace.toml` `[mounts]` 须获本机显式挂载授权（否则忽略并报 `W_UNTRUSTED_MOUNT_IGNORED`），MCP `roots/list` 拒绝系统及凭据敏感目录且全部挂载点严格只读；工作区内受保护控制路径（`.git/**`、`.raben/**`、`.mcp.json`、`.cursor/**`、`.github/**` 等）无条件禁止外部写入/删除（`ERR_PATH_ESCAPE`）；支持 `[privacy]` Zero-PII 零样本脱敏画像；SQL 仅允许只读查询与已注册表名，`$param` 仅限标量字面量绑定，禁止一切表函数与无条件 `CROSS JOIN`；HTTP 传输校验 Bearer + `Origin` + `Host`；IPC 令牌仅存于用户私有运行时目录（`lstat` 校验 `0700` 所有权 + `O_NOFOLLOW` 防符号链接劫持），绝不写入工作区。
- **可访问性不变式（ADR-0009）**：主题 Token 必须通过 `scripts/check_contrast.py`（每套主题 **64 项**共 512 项 WCAG 2.x AA / 胶囊 / 涨跌语义色 / 纸面 / 暗色打印图表色板 / 控件边框 ≥ 3:1 / 图表色 ΔE + HTML 原型禁用静态及动态 `var(${...})` 非文本色作文字色与活跃控件边框、`<12px` 字号与 WAI-ARIA `tablist/tab`/`dialog` 静态扫描）CI 门禁；Canvas 网格必须提供 ARIA `grid` 镜像；全部交互可键盘完成。
- **Ed25519 离线 Soft Gate、平台安全随包 CLI 与默认零遥测不变式**：桌面端商业授权采用本地 Ed25519 离线验签 + 编译期 `RABEN_BUILD_RELEASED_AT`（断网永久可用 + 永久回退期），Free 可预览 Pro 功能仅在导出 / 批量保存时温和引导；更新期后的新版本绝不自动安装（Flatpak 构建禁用内置自更新器）；桌面安装包随附 `raben` CLI 与一键 MCP 宿主注册（macOS Hardened Runtime 独立签名 + `~/.local/bin/raben`、Linux AppImage 持久拷贝至 `~/.local/bin/raben` 禁写 `/tmp/.mount_*`、Flatpak `flatpak run --command=raben`、Windows 用户态 `PATH`，契约 03 §4.2）；默认 0 埋点、0 静默联网。

### 11.2 留给实现者自行决定的部分
- MCP Rust 协议库（官方 `rmcp` crate 或轻量自研 JSON-RPC 2.0 传输层）。
- CLI 无头模式下 Deck HTML → PDF 的系统无头浏览器探测与子进程超时封装细节（探测顺序见契约 03）。
- Typst 集成方式（作为库直接嵌入，或经 `typst` crate 的 World 抽象自建字体与资源加载）。
- Sheet 视口二进制帧的具体布局（Arrow IPC 或自定义紧凑列式格式），以 Spike S2 的结果为准。
- 支付 MoR（Paddle / Lemon Squeezy）Webhook 与密钥签发服务端具体部署方案。

---

## 12. 前瞻性扩展点（现在预留、以后兑现）

| 方向 | 现在就要做的预留 | 兑现阶段 |
|---|---|---|
| **零样本脱敏画像模式（Zero-PII Schema Mode）** | `workspace.toml` `[privacy]` 支持 `allow_sample_rows = false` 与 `redact_columns` 通配符掩码，使 `csv_profile` 与 `raben://sheet/{+path}/profile` 仅暴露列 Schema / 聚合统计 / 公式而零客户 PII 明文出境，赋能金融/医疗合规场景下“云端 LLM 写逻辑、本地 Polars 算数据”（契约 01 §1.4、契约 02 §2.1） | Phase 1 |
| **CLI 机器自省协议（`raben --schema`）** | 与 `raben-mcp` 共享 `raben-core` 单一 `ToolRegistry` 元数据注册表，通过 `raben --schema [subcommand]` 一次性导出 CLI 参数 JSON Schema 及 27 错误码 + 7 警告码字典，让 Claude Code / Codex / Gemini CLI 等终端型 Agent 零幻觉直调（契约 02 §2、契约 04 §3） | Phase 1 |
| **W3C Web Annotation 标准批注锚点（`TextQuoteSelector`）** | `.comments.json` 的 `anchor` 严格对齐 W3C `TextQuoteSelector`（`type` / `exact` / `prefix` / `suffix`，保留 `quote` 向后兼容读取别名），为未来与 Hypothesis、Readwise、Obsidian 批注插件及 Word `.docx` 批注互通提供零损标准接口（契约 01 §2.2） | Phase 2.1+ |
| **逐字节可复现交付编译（`SOURCE_DATE_EPOCH` / `--reproducible`）** | 开启时 HTML CSP `nonce` 由 `BLAKE3_keyed("raben-csp-nonce", 输入内容哈希)` 确定性派生，HTML `data-raben-cite` 与 Typst PDF 元数据时间固定为 `SOURCE_DATE_EPOCH`，确保同一源码连续构建零字节差异、可在金融/审计 CI 中做哈希断言（契约 03 §1.6） | Phase 1.5 |
| **参数化报告与类型安全 SQL 绑定（`$param`）** | Frontmatter 预留 `params: { region: "APAC" }`，`raben-view` / `csv_query_sql` 支持 `$param` 占位符并在 AST 层做类型化标量字面量绑定（CLI `--param key=val` / MCP `params`），为 Pro 批量交付流水线奠定零拼接安全基石（契约 02 §2.3、契约 03 §1.2） | Phase 1（查询）/ 1.5（编译）/ 2.1+（Pro 批量） |
| **MCP `roots` / `[mounts]` 受信任命名只读参考挂载** | 支持将跨目录共享数据仓挂载为只读别名（`@shared/...`；外部 `workspace.toml` `[mounts]` 强制经本机 `trusted_workspaces.json` 授权，`roots/list` 过滤系统/凭据敏感目录），复用同等 `canonicalize` 沙箱校验并永久阻断任何写操作与 ChangeSet 落盘，实现大型公共 CSV 零拷贝安全引用（契约 01 §1.3） | Phase 1 |
| **MCP 聊天内嵌沙箱 HTML 预览（`raben://changeset/{id}/preview/{op_id}`）** | 暴露第 3 个动态资源模板（`mimeType: "text/html"`），无条件执行脚本剥离并注入 `default-src 'none'` CSP（即使原暂存产物开启 `--allow-scripts`），使支持 MCP Apps / Rich UI 的宿主可直接在聊天窗口安全内嵌即时交互预览（契约 02 §2.1） | Phase 1.5 |
| **汇报与数据文档 CI Linter（`raben check`）** | 基于 `formula-deps.json` 与 LF 归一化 `data-raben-cite` 哈希指纹，提供只读 `raben check [dir] [--strict] [--json]` 在 CI 中跨平台一致拦截“源表已改但报告/Deck 数字未重编”、公式 `#REF!/#CYCLE!` 与断链 | Phase 1.5 |
| **数字血缘与防幻觉溯源（`data-raben-cite`）** | `{{raben: ...}}` 与 `raben-view` 编译期自动注入数据源路径、`source_sha256`（`\r\n → \n` 归一化）、SQL 与行数指纹，支持悬停核验与桌面端一键跳回源表定位（契约 03 §1.2） | Phase 1.5（产物）/ 2.0（桌面跳源） |
| **SVG 图表读屏无障碍 + 下游 AI 免 OCR 直读** | 纯 Rust `raben-view` `<svg>` 默认内嵌 `role="img" aria-labelledby`、`<title>`/`<desc>` 结构化指标摘要与线型/点形冗余编码（契约 03 §1.2） | Phase 1.5 |
| **MCP 动态资源模板与进度/取消协议** | 暴露 `raben://doc/{+path}/outline`、`raben://sheet/{+path}/profile` 与 `raben://changeset/{id}/preview/{op_id}`（RFC 6570）支持 `@` 零 Tool Call 挂载上下文与内嵌预览；长任务支持 `notifications/progress` 与 `notifications/cancelled`（契约 02 §2.1 / §2.1.1） | Phase 1 / 1.5 |
| **企业合规审计溯源包（Audit Trail Bundle）** | 远期预留 `--provenance-manifest` 随 PDF/HTML 导出签名审计清单 JSON（源 CSV 哈希、公式版本、ChangeSet 人类 `Accept` 审阅链，契约 03 §1.2） | Phase 2.1+（Pro / Commercial） |
| **Agent Skill 零配置自引导** | `raben init --agent-skill`（默认固定 `--write-mode review`）与桌面端 Start Center 三平台持久路径一键 MCP 宿主注册，主流 Agent 打开目录即获完整审阅协议认知 | Phase 1（CLI）/ 2.0（桌面） |
| **多模态排版视觉自检** | 预留可选只读 MCP 工具 `deck_render_preview` 输出指定幻灯片或 PDF 页低开销缩略图，供多模态 Agent 提交前自检文字溢出与截断（契约 02 §2.1） | Phase 2.0 |
| **Sidecar 语义级 Git 三路合并** | `meta/sheets/*.meta.json` 采用确定性键序输出，预留 `raben git-merge-driver` 按单元格坐标/列名/图表 ID 做无冲突结构化合并（契约 01 §2.6） | Phase 2.1+ |
| **表格式数据源泛化（`DataSourceKind`）** | Sidecar `source_kind` 抽象表数据源类型，CSV/TSV 保持默认，未来可零破坏挂载只读 Parquet / DuckDB / SQLite / JSONL 并复用同一套视图与引用管线（契约 01 §2.6） | Phase 2.1+ / 按需求 |
| **MCP 规范演进** | 声明目标协议版本（`2025-06-18`+）并按规范协商降级；全部工具声明 tool annotations（`readOnlyHint` / `destructiveHint` / `openWorldHint`）与 `outputSchema` + `structuredContent`；`raben://changesets/pending` 支持资源订阅；`auto` 模式的危险操作在宿主支持时走 elicitation 确认（契约 02 §2.1.1） | Phase 1 |
| **反向托管 Agent** | 内置 AI 侧栏的实现路径保留两条：BYOK 直连模型，或通过 ACP 类 Agent 宿主协议托管 Claude Code / Gemini CLI 等外部 Agent，共享同一套 ChangeSet 审阅 | Phase 2.5 |
| **提示词注入防护** | 审阅 UI 高亮零宽/双向控制字符、新增脚本与外链；`blob_output` 必须展示溯源链与源码视图（契约 02 §6） | Phase 1（CLI）/ 2.0（桌面） |
| **内核可移植性** | `raben-core` 公共 API 同步、无 GUI、可 FFI（UniFFI / C ABI）；`doc_md` 与 `formula` 必须能编译到 `wasm32`（CI 作业，ADR-0001） | Phase 1 末 |
| **RTL 语言** | 前端只用 CSS 逻辑属性，Lint 强制（契约 03 §2.4） | Phase 2.0 起 |
| **排版引擎** | Typst 作为 Doc / Sheet 的 PDF 后端（ADR-0004），未来可扩展书籍、论文模板 | Phase 1.5 |
| **Schema 演进** | 所有 JSON / TOML 带 `version`，读取时向前迁移，并遵守“新版本可读旧格式、未知字段原样保留”（契约 04 §4） | Phase 1 |

---

<a id="phase-0-spike"></a>
## 13. Phase 0 技术 Spike 计划（2 周量化消险）

> **目标**：在编写正式 `crates/*` 产品代码前，用最小可运行原型把 4 项最大的技术不确定性转化为可复现基准数字，回写对应 ADR（`Proposed 🧪 → Accepted / Superseded`）。  
> **隔离原则**：Spike 原型代码存放于独立目录 `spikes/<id>/`，**严禁直接合入 `crates/`**；测量脚本与基准语料须可一键复现。

### 13.1 统一基准环境与测试语料

| 平台 | 基准机器配置 | 系统 WebView 内核 |
|---|---|---|
| **macOS** | Apple M1 / 16 GB | `WKWebView`（系统内置） |
| **Windows** | Ryzen 5 5600 / 16 GB，Windows 11 | `WebView2`（Evergreen） |
| **Linux** | Ryzen 5 5600 / 16 GB，Ubuntu 24.04 | `WebKitGTK 4.1` |

- **标准测试语料（`spikes/fixtures/`）**：
  1. `1,000,000 行 × 18 列` 混合 CSV（含数值、文本、ISO 日期、空值、CJK 与藏文深叠加字段，另附欧洲 `;` 分隔 + `1.234,56` 千分位小数与 Windows `CRLF` 换行对照表）；
  2. 中英藏三语综合报告 `sample-report.md`（含 GFM 表格、Mermaid 流程图/时序图、200 条常用 LaTeX 公式、动态页眉页脚、`<!-- page: landscape -->` 横向插页与内联 HTML 标签）。

<a id="spike-s1"></a>
### 13.2 S1 · 分析引擎双层体积包络与性能（→ [ADR-0003](./adr.md#adr-0003) · 第 1 周）

| 验证任务 | 交付产出 |
|---|---|
| 以最小 feature 集构建 `polars` + `polars-sql` CLI 原型，实现 `profile` / `query`（含欧洲 `;` + 整格正则千分位剥离解析与 `CRLF/LF` 逻辑归一化哈希验证） | `spikes/s1-polars/` |
| 以 Apache DataFusion 实现同等 `profile` / `query` 对照原型 | `spikes/s1-datafusion/` |
| 实现 `sqlparser` AST 白名单层，验证表函数逃逸拦截、`$param` 类型化标量绑定与无条件 `CROSS JOIN` 防 OOM 拦截 | 安全负例 100% 拦截 |
| 开启 `lto = "fat"` + `codegen-units = 1` + `strip = "symbols"`（Linux `musl` 对比默认 `malloc` vs `mimalloc`）实测双层体积包络（CLI ≤ 35 MB 拉伸 / ≤ 55 MB 上限；Desktop ≤ 25 MB 拉伸 / ≤ 32 MB 上限）、冷启动、1M 行 profile 耗时与 SQL 兼容率 | `spikes/s1-report.md` |

<a id="spike-s2"></a>
### 13.3 S2 · Canvas 虚拟网格帧率与二进制通道（→ [ADR-0008](./adr.md#adr-0008) · 第 1 周）

| 验证任务 | 交付产出 |
|---|---|
| 构建 Tauri v2 最小壳 + HTML5 Canvas 虚拟网格，对比 JSON `invoke` 与 `Channel` 二进制列式帧传输 | `spikes/s2-grid/` |
| 实现 `64×32` 瓦片方向预取 + 前端 LRU 缓存，自动连续滚动 10 s 采集帧时间分布 | `p50 / p95 / p99` 帧时间报告 |
| 叠加视觉隐藏 ARIA `role="grid"` 镜像，使用 VoiceOver 与 NVDA 手工验证单元格朗读与焦点同步 | 无障碍录屏与核对单 |
| 验证三种系统 WebView 下藏文深叠加音节绘制、字体度量自适应行高（≥ `32px`）及系统藏文 IME 组合输入 | 三平台截图 + 检查表 |

<a id="spike-s3"></a>
### 13.4 S3 · 双引擎打印 / PDF 一致性与藏文排版（→ [ADR-0004](./adr.md#adr-0004) / [ADR-0012](./adr.md#adr-0012) · 第 2 周）

| 验证任务 | 交付产出 |
|---|---|
| 将 `sample-report.md` 经内嵌 `typst` 库编译为 PDF，并与三平台 WebView HTML 打印输出做页数与版面对照 | `spikes/s3-typst/` + 三平台对比图 |
| 评测纯 Rust Mermaid 渲染器在 flowchart / sequence 样例集上的可用率，以及无浏览器 CLI 导出 PDF 的占位框降级（`W_MERMAID_NOT_RENDERED`）与 `--strict` 阻断 | 可用率报告 + 降级样张 |
| 评测 200 条常用 LaTeX 公式转 Typst math 覆盖率，以及转换失败回退 KaTeX 预渲染 SVG 的 HTML/PDF 视觉差异 | 公式双端截图差异报告 |
| 验证 `<!-- page: landscape -->` 跨引擎横向插页、原始内联 HTML 白名单降级（`W_RAW_HTML_DEGRADED`）、`TypstWorld` `#read("../..")` 路径沙箱拦截与藏文 `\p{L}\p{M}\p{N}` Slug 保留 | 安全与排版断言用例 |
| 使用 `tibetan-corpus.md`（深叠加、梵文转写如 `ཧཱུྃ`、长段、宽表、页眉页脚）测试 tsheg 音节断行、PDF `ToUnicode` 逐字符提取一致性、HTML 字体子集 GSUB/GPOS 闭包，并组织 1–2 位母语用户对比评审 Noto Sans Tibetan vs 乌金体衬线字体 | `spikes/s3-report.md` + 母语评审记录 |

<a id="spike-s4"></a>
### 13.5 S4 · Excel 公式权威语义与跨表级联（→ [ADR-0005](./adr.md#adr-0005) · 第 2 周）

| 验证任务 | 交付产出 |
|---|---|
| 实现首批 21 个核心函数的标量解释器（A1 解析 + 稀疏 DAG + 十进制 half-away-from-zero 舍入），建立 ≥ 500 条真实 Excel 导出兼容语料 | `spikes/s4-formula/` + `formula-corpus.csv` |
| 实现 `SUM / AVERAGE / COUNT / IF / ROUND` Polars 向量化下推路径，运行 10 万随机样本 `proptest` 标量 vs 向量零差异测试及 1M 行整列求值基准 | 差分测试与性能报告 |
| 验证 `row_key` 主键行锚定在外部插入/删除/排序行后的公式重定位，以及 `formula-deps.json` 跨表拓扑级联重算与 `TODAY()/NOW()` 缓存重建零 diff 冻结 | 级联与冻结用例通过表 |

### 13.6 Phase 0 出口评审清单（第 2 周末）
- [x] 提交 `s1-report.md` ~ `s4-report.md` 四份量化测量报告（保存在内部主仓 `spikes/` 目录）；
- [x] 轨道 A 定稿：将 [ADR-0003](./adr.md#adr-0003) / [ADR-0005](./adr.md#adr-0005) 由 `Proposed 🧪` 更新为 `Accepted` 并移除对应 `🧪` 标记（Phase 1 无头引擎准入 **GO**）；
- [x] 轨道 B 签收：已完成 Windows 11 `WebView2` / Ubuntu 24.04 `WebKitGTK 4.1`（`RF_TILE_V2` 复测 `59.96 FPS / p95 = 23 ms`）10 s 滚动帧率与三平台 PDF 页数一致对照、VoiceOver/NVDA 读屏、macOS/Linux 藏文 IME 截图及 `Jomolhari-Regular.ttf` 样张签收，`ADR-0001`–`ADR-0013` 已全部转为 **`Accepted`**。
