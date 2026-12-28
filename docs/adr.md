# RabenFolio 架构决策记录总集（Architecture Decision Records）

> 所属体系：[设计文档总览](./README.md) · 主规范：[产品与架构设计规格书 v1.0](./architecture.md) · 修订日期：2026-12-25  
> 决策状态约定：
> - **Accepted**：已正式定稿，后续变更须新增 ADR 取代（Superseded）。
> - **Proposed 🧪**：工程倾向方案，须通过 [Phase 0 技术 Spike](./architecture.md#phase-0-spike) 的量化基准验收后转为 Accepted。
> - **Superseded**：已被后续 ADR 取代，仅保留历史背景。
>
> 品牌标识（曜石折纸渡鸦 Logo）与 8 套官方主题的审美方向属产品与品牌定稿资产；其可访问性对比度与色弱区分度受 CI 门禁强约束（见 [ADR-0009](#adr-0009)）。

---

## 决策总览索引

| 编号 | 决策标题 | 状态 | 量化验证 / 守护机制 |
|---|---|---|---|
| [ADR-0001](#adr-0001) | Headless Rust 内核 + Tauri v2 桌面端 | Accepted | `wasm32` 编译 CI 作业 |
| [ADR-0002](#adr-0002) | 纯文本一等公民与 `.raben/` 可提交 / 本地私有拆分 | Accepted | 克隆零漂移与零脏改动集成测试 |
| [ADR-0003](#adr-0003) | 分析引擎选型：Polars（备选 DataFusion）与双层体积包络 | Accepted | Spike S1 + Spike S3 四合一 |
| [ADR-0004](#adr-0004) | 打印 / PDF 管线：Doc/Sheet 走内嵌 Typst，Deck 走浏览器沙箱 | Accepted | Spike S3 + 三平台 CI (`52067658538`) |
| [ADR-0005](#adr-0005) | 公式引擎唯一权威语义（Excel）与行锚定、跨表级联、易失冻结 | Accepted | Spike S4 |
| [ADR-0006](#adr-0006) | ChangeSet 四阶段提交日志、锁外预计算与 `(数据, Sidecar)` 原子配对 | Accepted | `proptest` 随机崩溃点注入 |
| [ADR-0007](#adr-0007) | 路线图分层：Phase 0 Spike → 收窄 Phase 1 → 桌面审阅器优先 | Accepted | 阶段出口评审 |
| [ADR-0008](#adr-0008) | Sheet 视口二进制通道、瓦片预取与 60fps 保底 + ARIA 网格镜像 | Accepted | Spike S2（三平台真机 + `RF_TILE_V2`） |
| [ADR-0009](#adr-0009) | 主题 Token 可访问性 CI 门禁（WCAG 2.x AA · 64 项/主题共 512 项） | Accepted | `scripts/check_contrast.py` |
| [ADR-0010](#adr-0010) | MCP / IPC 与工作区安全沙箱加固（Workspace Trust / SQL / PDF 断网 / Zero-PII） | Accepted | 安全黑盒契约测试集 |
| [ADR-0011](#adr-0011) | 品牌化导出分层：开源页眉页脚原语 + Pro Brand Kit | Accepted | 导出 Golden + `cargo-deny` 零授权依赖 |
| [ADR-0012](#adr-0012) | 藏文（`bo`）内容一等支持与藏文界面本地化解耦 | Accepted | Spike S2/S3 + 藏文黄金样张 + 母语评审 |
| [ADR-0013](#adr-0013) | 桌面端保持独立 `externalBin` 双二进制与分形态安装包体积门禁 | Accepted | `scripts/verify_release_artifacts.py` + `desktop-release.yml` |

---

<a id="adr-0001"></a>
## ADR-0001：Headless Rust 内核 + Tauri v2 桌面端

- **状态**：Accepted · **日期**：2026-12-25

### 背景
产品需同时提供单二进制 CLI、标准 MCP Server 与现代桌面工作台；桌面端核心高频场景包括 HTML 交互报告渲染与点选审查、Markdown 富文本与 CJK/藏文复杂输入法（IME）、以及百万行级数据表格浏览与编辑。

### 决策
- 全部领域逻辑沉淀在零 GUI 依赖的 `raben-core`（Rust）中；CLI、MCP Server、Tauri 桌面端以及远期移动端均为薄壳。
- 桌面端采用 **Tauri v2 + Web 前端**（`React 19` + `TypeScript` + `Tailwind v4` + `TipTap/ProseMirror` + `CodeMirror 6` + 定制 HTML5 Canvas 虚拟网格）。
- `raben-core` 公共 API 须保持**同步、无 GUI、可 FFI 化**边界：预留 UniFFI / C ABI 接口，其中 `doc_md` 与 `formula` 子模块必须可编译至 `wasm32-unknown-unknown`（为后续 Publish 在线预览与移动端共享内核做准备）。

### 备选方案
- **Rust Core + Flutter 全端**：桌面端内嵌 HTML 报告面临 WebView Z-order 遮挡与焦点抢占问题，长文档富文本及 CJK/藏文 IME 自研成本极高。
- **纯 Rust 原生 UI（GPUI / Slint / iced）**：缺乏完整现代浏览器 HTML/CSS 渲染引擎与成熟富文本编辑生态。

### 后果与验证
- **正面**：MVP 交付周期缩短 2–3 倍；HTML/MD 与高密度桌面 UI 体验最佳；核心壁垒完全沉淀于开源内核。
- **负面**：三平台系统 WebView（WKWebView / WebView2 / WebKitGTK）在分页打印与 Canvas 帧率上存在差异，分别由 [ADR-0004](#adr-0004) 与 [ADR-0008](#adr-0008) 消解。
- **验证**：Phase 1 末起在 CI 启用 `cargo build -p raben-core --target wasm32-unknown-unknown --no-default-features --features doc_md,formula`。

---

<a id="adr-0002"></a>
## ADR-0002：纯文本一等公民与 `.raben/` 可提交 / 本地私有拆分

- **状态**：Accepted · **日期**：2026-12-25

### 背景
工作区磁盘上的 `.md` / `.csv` / `.html` 必须保持 100% 纯净文本，因此单元格公式、数字格式、非侵入式文档批注与多 Sheet 工作簿映射均存储在 `.raben/meta/` Sidecar 中。若将整个 `.raben/` 目录加入 `.gitignore`，执行 `git clone` 或跨设备同步后所有公式与批注将全部丢失，违背“零锁定、Git 友好”的核心目标。

### 决策
将 `.raben/` 严格拆分为**可提交项目语义**与**本机私有机器态**两层，并在工作区初始化时自动生成 `.raben/.gitignore`：

| 类别 | `.raben/` 子路径 | Git 策略 |
|---|---|---|
| **可提交（声明性项目语义）** | `workspace.toml`、`meta/`（公式、格式、图表、批注、工作簿映射、视图偏好） | ✅ 随项目提交 |
| **本地私有（易变机器状态）** | `snapshots/`、`changesets/`、`recovery/`、`locks/`、`cache/`（含 `cache/state/` 哈希、指纹、公式求值缓存、跨表依赖索引、浏览位置） | ❌ 自动忽略 |

- **零噪声提交铁律**：凡是“每次打开、浏览或保存都会变化”的易变字段（`last_csv_sha256`、`content_fingerprint`、`formula_cache`、`formula-deps.json`、`last_slide`）一律严禁写入 `meta/`，只能写入本地 `.raben/cache/state/`；Sidecar JSON 采用稳定键排序 + 2 空格缩进写出，最大化降低 Git 合并冲突面（详见 [契约 01 §1.1 / §2](./contracts/01-storage-and-formula-contract.md)）。
- **非 Git 便携流转**：提供 `raben meta export --portable <file>` 将 Sidecar 导出为同目录 `<file>.raben.json`。
- **令牌物理外置**：本地 IPC 鉴权令牌绝不写入工作区（见 [ADR-0010](#adr-0010)）。

### 后果与验证
- **正面**：公式与批注随 Git 仓库无损流转；快照与待审暂存产物完全不污染版本历史。
- **负面**：多人并发修改同一 Sidecar JSON 可能出现行级冲突，后续通过 `raben git-merge-driver` 结构化三路合并解决。
- **验证**：① 初始化工作区 → 写入公式与批注 → `git clone` 至新目录 → 打开后公式与批注完整且零漂移误报；② 只读打开、浏览或重建缓存后，`git status` 中 `meta/` 必须零变更。

---

<a id="adr-0003"></a>
## ADR-0003：分析引擎选型 Polars（备选 DataFusion）与双层体积包络

- **状态**：Accepted · **日期**：2026-12-26（原 Proposed 日期 2026-12-25）

### 背景
Sheet 引擎需要支撑百万行 CSV 秒级统计画像、筛选、聚合与只读 SQL 查询，同时受限于单二进制 CLI 快速冷启动与轻量桌面安装包目标。`polars` + `polars-sql` 的二进制体积及 Linux `musl` 多线程内存分配锁争用需通过实测锁定边界，且原生 Polars SQL 的表函数存在路径逃逸面。

### 决策
- 采用 **Polars**（经 `raben-core` 内部 `AnalysisEngine` Trait 隔离），**严禁引入伞包 `polars` 与 `polars-stream`**；直接依赖裁剪后的子 crate（`polars-core`、`polars-io`、`polars-lazy`、`polars-sql` `0.55.2`，`default-features = false`），彻底剔除 `reqwest`/`rustls`/`object_store`/`polars-parquet`。
- Release 构建强制开启 **`opt-level = "z"`**、`lto = "fat"`、`codegen-units = 1`、`strip = "symbols"`、`panic = "abort"`（仅允许百万行计算热点子 crate 按需覆写 `opt-level = 2/3`）；Linux `musl` 静态构建显式启用 **`mimalloc 3.7.3`** 替代默认 `musl malloc`。
- 所有 SQL 查询强制先过 **`sqlparser 0.62`** AST 白名单沙箱（禁止一切表函数与无保护 `CROSS JOIN`，见 [ADR-0010](#adr-0010)），并在全量内存加载前执行 `check_eager_memory_budget` 预检（超限返回 `ERR_FILE_TOO_LARGE`）。
- **正式否决当前切换 DataFusion**：尽管 DataFusion `56.0.0` 在 SQL 兼容率（`20/20`）与流式 RSS（`91.5 MiB`）上领先，但其裁剪后静态 `musl` 单引擎体积达 **`70.90 MB`**（单独突破 `55 MB` 上限 `+15.90 MB`）。

### 备选方案
- **Apache DataFusion**：因单引擎体积超限否决。
- **DuckDB**：C++ 依赖增加静态交叉编译与体积负担，仅作最后备选。

### 实测验证结果（Spike S1 + Spike S3 四合一）
| 指标 | 量化目标 | 实测结果 | 判定 |
|---|---|---|---|
| 单引擎 `musl + mimalloc` 体积（`opt-level = 3`） | 留出 Typst/ICU4X/藏文字体余量 | 裁剪版 Polars **`39.03 MB`** vs 伞包 `53.10 MB` vs DataFusion `70.90 MB` | **PASS** |
| 四合一 `musl` 单二进制（Polars + Typst + ICU4X `bo` + 藏文字体 + `mimalloc`） | ≤ 35 MB 拉伸 / **≤ 55 MB 上限** | `opt-level = 3`：`76.43 MB`（超限）；**`opt-level = "z"`：`49.91 MB`（`gzip -9 = 20.97 MiB`）** | **PASS** |
| CLI 冷启动（`--version`，20 次中位数 / P95） | ≤ 80 ms | **`2.44 ms` / `3.01 ms`** | **PASS** |
| 1M 行 × 18 列 CSV `profile`（3 次中位数） | ≤ 2,000 ms | **`456.8 ms`**（vs 默认 `musl malloc` `517.7 ms`，提速 `1.13×`） | **PASS** |
| SQL 兼容语料 / 安全负例拦截 | ≥ 95% / 100% | **`19/20 (95.0%)`**（仅 Q11 `LEFT JOIN ... GROUP BY r.region` 需避开）/ **`17/17 (100%)`** | **PASS** |

---

<a id="adr-0004"></a>
## ADR-0004：打印 / PDF 管线 —— Doc/Sheet 走内嵌 Typst，Deck 走浏览器沙箱

- **状态**：Accepted · **更新日期**：2026-12-27（轨道 A 与三平台 PDF 一致性 `rust-ci` `52067658538`、macOS/Win11 交互式 CJK+藏文核验及 `Jomolhari-Regular.ttf` 样张签收全部通过）

### 背景
macOS `WKWebView`、Windows `WebView2` 与 Linux `WebKitGTK` 三套浏览器内核的分页排版不一致，且 WebKit 系不支持 CSS `@page` 页边距盒（无法原生渲染动态 `{{page}} / {{total_pages}}` 页眉页脚）；同时无头服务器与 CI 环境往往未安装 Chrome。

### 决策（倾向）
| 导出路径 | 排版渲染引擎 | 核心机制与边界 |
|---|---|---|
| **Doc（`.md`）→ PDF / 打印** | **内嵌 Typst**（纯 Rust） | Markdown AST → 结构化 Typst 节点；原生支持动态页眉页脚、页码、分栏、镜像装订边距、`<!-- page: landscape -->` 横向插页、封面与目录；`rustybuzz` 负责 CJK 与藏文复杂整形 |
| **Sheet（`.csv`）→ PDF / 打印** | **内嵌 Typst**（纯 Rust） | 原生支持横向一页宽缩放、每页重复表头、网格线、选区打印与大表防误打护栏 |
| **Deck（`.html`）→ PDF / PNG** | **隔离浏览器引擎**（桌面 WebView / CLI Chromium） | 固定比例幻灯片一页一幅；渲染前强制执行沙箱内相对资源 `data:` 内联、白名单脚本剥离、`default-src 'none'` CSP 与 Chromium `--host-resolver-rules` 断网（[契约 03 §1.4](./contracts/03-pipeline-i18n-shipping-contract.md)） |

- **预览即产物**：桌面端 `Ctrl/Cmd + P` 打印预览对 Doc/Sheet 直接展示 Typst 输出，三平台 100% 一致；编辑态 `Page Mode` 定位为轻量近似分页视图。
- **无浏览器环境下的 Mermaid 策略**：编译期默认将 Mermaid 预渲染为静态矢量 SVG 嵌入 HTML/Typst；Spike S3 同时评估纯 Rust Mermaid 渲染器（flowchart/sequence 覆盖率 ≥ 80% 即作为 CLI 首选）。若 CLI 环境既无纯 Rust 覆盖又无系统浏览器，PDF 默认输出“等宽源码占位框”并附警告 `W_MERMAID_NOT_RENDERED`（`--strict` 下报 `ERR_MERMAID_RENDERER_UNAVAILABLE`）。
- **双引擎数学公式一致性**：源码统一以 LaTeX 为准；HTML 走离线 KaTeX，PDF 走 `LaTeX → Typst math` 转换，无法转换的公式自动回退为 KaTeX 预渲染矢量 SVG 嵌入 PDF（附 `W_FORMULA_FALLBACK_SVG`），CI 以 ≥ 200 条黄金公式做双端截图比对。
- **原始内联 HTML 白名单与 `TypstWorld` 沙箱**：Typst 管线直通轻量安全内联标签子集（`<br>`、`<sub>`、`<sup>`、`<kbd>`、`<u>`、`<mark>`、`<details>/<summary>`、本地 `<img>`），超限复杂 HTML 块降级为带框文本并附 `W_RAW_HTML_DEGRADED`；`TypstWorld` 虚拟文件系统强制复用工作区路径沙箱、全量转义特殊字符并限制单次排版 `15 s` / `2,000` 页上限（越界报 `ERR_TYPST_SANDBOX_VIOLATION`）。

### 验收标准（Spike S3）
- 含中英藏三语、表格、Mermaid、公式、页眉页脚与横向插页的样例报告在三平台输出 PDF 页数完全一致；
- Typst 引入在 CLI 总体积包络（≤ 35 MB 拉伸 / ≤ 55 MB 上限）内消化，20 页文档渲染耗时 **≤ 1.5 s**；
- `LaTeX → Typst math` 200 条常用公式直接转换率 **≥ 90%**（其余 100% 无损回退 SVG）；
- 藏文 PDF 的 `ToUnicode` 映射完整，文本提取与原文逐字符 100% 一致。

### Phase 0 轨道 A 实测结论（Spike S3）
- **全部轨道 A 指标已通过**：24 页三语 `sample-report.md` 渲染 **`17.6 ms`**（中位数）、`200 / 200 (100.0%)` LaTeX 公式直转并经 `typst 0.15.1` 真实编译、`TypstWorld` 越界/符号链接/超时/页数护栏全部拦截、`opt-level = "z"` 四合一 `musl` 单二进制实测 **`49.91 MB`**、`Jomolhari-Regular.ttf` `ToUnicode` 提取严格逐字 **`100%`** 一致。
- **待轨道 B 签收（转 `Accepted` 前必过）**：Windows / Linux / macOS 三平台页数一致性对照及 1–2 位藏文母语用户对 `Jomolhari` vs `Noto Serif Tibetan` 样张评审签收。

---

<a id="adr-0005"></a>
## ADR-0005：公式引擎唯一权威语义（Excel）与行锚定、跨表级联、易失冻结

- **状态**：Accepted · **日期**：2026-12-26（原 Proposed 日期 2026-12-25）

### 背景
单格 A1 公式、整列派生公式与 Polars 向量化求值在空值、类型提升、错误传播与舍入规则上若存在多套语义，会导致同一公式在单格与大表下推时结果不符；此外外部脚本对 CSV 插入或排序行后，纯 A1 行号坐标会错位；跨文件引用与 `TODAY()/NOW()` 若处理不当，则会破坏“磁盘 CSV 始终存真实值”与“只读打开零 Git diff”两条核心不变式。

### 决策
1. **唯一权威语义 = Excel 标量语义**：由 `raben-core` 标量公式解释器定义权威行为（财务 `ROUND*` 采用十进制 half-away-from-zero）；Polars 向量化下推仅作为性能优化，仅对通过 `proptest` “标量 vs 向量”零差异测试的白名单函数启用。**关键实测护栏**：Polars `0.55.2` `RoundMode::HalfAwayFromZero` 在二进制浮点 `±1.005`（`num_digits != 0`）上与 Excel 十进制舍入存在偏差，因此 `ROUND` 向量下推严格限定于 `num_digits == 0` 的纯有限数值列，其余 `num_digits != 0` 与混合类型一律走十进制权威路径。
2. **列级公式统一采用 Excel 结构化引用**：Sidecar `column_formulas` 使用 `=([@revenue]-[@cost])/[@revenue]` 语法，不再混用 SQL 派生列（旧版 `expr_sql` 读取时自动迁移至 `legacy_expr_sql`）。
3. **表头坐标与主键行锚定（Row Anchor）**：`header_row: true` 时 A1 第 1 行即表头行；声明 `row_key` 主键列后，单格公式同步记录 `cell_formula_anchors: { row_key_value, column }`，检测到外部 CSV 行变动时优先按主键值自动重定位坐标，未命中时再弹出三选一漂移处理条（绝不静默覆写磁盘数据）。
4. **跨表引用反向依赖与同事务级联重算**：本地 `.raben/cache/state/formula-deps.json` 维护跨 CSV 引用拓扑图；上游表保存或经 ChangeSet 修改时，同事务自动生成 `csv_cascade_recalc` 级联重算下游 CSV（拆单剔除下游表时报 `W_FORMULA_DEPENDENT_STALE` / `--strict` 报 `ERR_CHANGESET_DEPENDENT_STALE`）。
5. **易失函数冻结语义**：`TODAY()` / `NOW()` 在普通打开浏览或 `git clone` 后重建 `cache/state/` 时一律冻结采用磁盘 `.csv` 当前已存值，仅在编辑公式或显式触发 `--volatile` / `recalculate_volatile: true` 时推进时钟。

### 实测验证结果（Spike S4）
- 首批 21 个核心函数在 **`529 / 529 (100.0%)`** Excel 兼容语料上通过；
- `SUM / AVERAGE / COUNT / IF / ROUND` 标量与 Polars 下推路径在 **`150,000 / 150,000`** 随机样本（`100k` 混合类型 + `50k` 强制 `used_polars == true`）下**零差异**；
- 100 万行整列 `=[@qty]*[@unit_price]` 下推求值耗时 **`0.53 ms` 中位数**（目标 `≤ 1,000 ms`）；
- `row_key` 行锚定重定位、跨 CSV 拓扑级联与环路 `ERR_FORMULA_CYCLE`、`TODAY()/NOW()` 冻结均验证通过。

---

<a id="adr-0006"></a>
## ADR-0006：ChangeSet 四阶段提交日志、锁外预计算与 `(数据, Sidecar)` 原子配对

- **状态**：Accepted · **日期**：2026-12-25

### 背景
操作系统单文件 `rename` 是原子的，但跨多文件（如 `CSV + Sidecar .meta.json + MD + HTML`）整单 `Accept` 不具备天然文件系统原子性；同时多个 MCP Agent、CLI 与桌面端可能并发读写工作区。

### 决策
1. **四阶段崩溃可恢复提交日志（`.raben/changesets/<id>/commit.journal`）**：
   - `PREPARE`：**在写锁外**预先完成耗时的大文件快照 `zstd` 压缩与同目录临时文件 `.<name>.raben-tmp-<id>` 写入 + `fsync`；随后获取工作区写锁 `.raben/locks/workspace.lock`，复核全部目标文件及配对 `.meta.json` 的 `base_hashes`（新建文件统一校验 `"absent"` 哨兵防 TOCTOU），将文件清单与 `prepared` 状态写入 `commit.journal` 并 `fsync`；
   - `COMMIT`：逐个执行原子 `rename(tmp → target)` 并追加 `renamed <path>`；
   - `FINALIZE`：刷新本地 `cache/state/` 指纹与 `formula-deps.json`，状态置为 `accepted`，日志写 `done`；
   - `RECOVERY`：任何进程打开工作区时检测到未 `done` 日志——处于 `PREPARE` 则清理临时文件回滚为 `pending`；处于 `COMMIT` 则前滚完成剩余 `rename`，保证工作区永远收敛于一致态。
2. **数据文件与 Sidecar 耦合原子对**：凡涉及 Sidecar 修改的操作，`base_hashes`、`commit.journal` 与快照 `manifest.jsonl`（记录 `meta_path` + `meta_blake3`）均将 `(数据文件, 配对 .meta.json)` 绑定为同一原子单元同步提交与回滚。
3. **分级锁超时与乐观并发**：OS 建议锁（`fd-lock` / Windows `LockFileEx`）交互写入超时 `lock_timeout_ms = 3,000 ms`，维护与提交操作超时 `maintenance_lock_timeout_ms = 30,000 ms`；ChangeSet 追加采用单调递增 `rev` 乐观并发（冲突报 `ERR_CHANGESET_REV_CONFLICT`）；SMB/NFS 网络盘自动检测并在 UI/CLI 提示并发保护降级。

### 验证方式
- 1 GB CSV 执行 `Accept` 时，写锁实际持有时间 **≤ 200 ms**；
- `proptest` 随机多进程交错追加 + 任意 `rename` 间隙注入崩溃点，断言恢复后工作区 100% 处于完整旧态或完整新态。

---

<a id="adr-0007"></a>
## ADR-0007：路线图分层 —— Phase 0 Spike → 收窄 Phase 1 → 桌面审阅器优先

- **状态**：Accepted · **日期**：2026-12-25

### 背景
按 **2 名全职工程师（Rust 内核 1 名、前端/Tauri 1 名）+ 0.5 名设计** 的真实产能，若在首版同时铺开完整富文本可视化编辑器、40+ 公式与 11 国界面翻译，会导致产品迟迟无法交付验证。

### 决策
确立“**先技术 Spike 消险 → 先发无头开源 MCP 引擎获客 → 桌面商业首版聚焦 AI 审阅 + 轻编辑 + 企业品牌化导出 → 按留存付费反馈深化重度编辑器**”的分层路线：

| 阶段 | 周期 | 核心目标与交付边界 |
|---|---|---|
| **Phase 0 · Spike** | 2 周 | 完成 S1–S4 四项量化原型验证，敲定 ADR-0003 / 0004 / 0005 / 0008 |
| **Phase 1 · 开源 MCP 引擎** | 6 周 | 路径沙箱、Workspace Trust、Zero-PII 画像、MD 大纲/读/Patch、Polars 画像与只读 SQL、ChangeSet + 快照、16 个 MCP 工具 + 3 个动态资源模板、`raben --schema` + CLI、`.xlsx → .csv`（仅值），CI 自动镜像开源上架 |
| **Phase 1.5 · 交付管线** | 6 周 | 21 函数公式引擎 + 跨表级联 + 易失冻结、`.xlsx ↔ .csv` 含公式与外链隔离、`MD+CSV → HTML/Typst PDF`（`data-raben-cite` 血缘、可复现构建、页眉页脚原语、藏文排版）、`raben check`、`raben-ipc` |
| **Phase 2.0 · 桌面审阅器（商业首版）** | 12 周 | Tauri v2 桌面壳、Start Center 一键 MCP 注册、ChangeSet Diff 审阅（含大表结构化 Diff）、三格式预览 + 轻编辑、统一打印预览、8 套主题、**Pro Brand Kit**、Ed25519 离线授权、藏文内容编辑、首批 3 种界面语言（`en` / `zh-CN` / `es`） |
| **Phase 2.1+ · 编辑器深化** | 按反馈迭代 | TipTap 可视编辑、W3C 批注、Sheet 冻结/筛选/条件格式/40+ 函数、Slide Sorter、双屏演讲者视图、纯 Rust DOCX、其余 7 种界面语言、Pro 批量流水线与透视表 |
| **Phase 2.5 / Phase 3** | PMF 后 | 内置 BYOK / 本地模型 AI 侧栏（或 ACP 反向托管 Agent）；RabenFolio Publish / Sync 与移动端 |

---

<a id="adr-0008"></a>
## ADR-0008：Sheet 视口二进制通道、瓦片预取与 60fps 保底 + ARIA 网格镜像

- **状态**：Accepted · **更新日期**：2026-12-28

### 背景
百万行表格滚动期间若每帧经 Tauri `invoke` 做 JSON 序列化，无法稳定跑进 8.3–16.7 ms 帧预算（尤其 Linux `WebKitGTK`）；同时纯 HTML5 `<canvas>` 对屏幕阅读器完全不可见。

### 决策
1. **紧凑列式二进制通道（`RF_TILE_V2` + `tauri::ipc::Response`）**：视口瓦片（`64 行 × 32 列`）由内核合并 Polars 分片与 `SheetEditOverlay` 后，以字典去重 + 空值位图紧凑列式帧 `RF_TILE_V2` 经 `tauri::ipc::Response` 批量推送（替代在三平台均发生 `number[]` 装箱的原型 `Channel<InvokeResponseBody::Raw>`）。
2. **方向预取与无阻塞绘制**：内核按滚动向量预取 `±2` 屏瓦片，前端维护 LRU 瓦片缓存，滚动绘制绝不同步阻塞等待 IPC。
3. **跨平台帧率承诺**：**全平台 60fps 保底，高刷设备尽力 120fps**。
4. **无障碍镜像**：Canvas 上方叠加视觉隐藏的 ARIA `role="grid"` DOM 镜像（仅挂载当前视口 + 活动单元格，同步 `aria-rowindex` / `aria-colindex` / `aria-rowcount`），键盘焦点与读屏播报以 ARIA 层为准。

### 验收标准（Spike S2）
- 1M 行 × 18 列连续快速滚动 10 s：macOS / Windows `p95 ≤ 16.7 ms`，Linux WebKitGTK `p95 ≤ 25 ms`；单瓦片请求往返 `≤ 4 ms`；
- VoiceOver 与 NVDA 可准确朗读活动单元格坐标、值与公式状态。

### Phase 0 轨道 A & macOS / Windows 11 实测结论（Spike S2）
- **macOS Apple M5 Max `WKWebView` + VoiceOver 实机通过**：1M×18 CSV 加载 **`164.76 ms`**，10 s 连续快速滚动 **`60.04 FPS`**（`601` 帧、`0` 帧超 `25 ms`），LRU 命中率 **`100.0%`**，单瓦片 RTT **`p95 = 1 ms`**，藏文行高 **`34px`**（`≥ 32px`），ARIA `role="grid"` DOM（24 挂载行）、**macOS VoiceOver 人工读屏（2026-12-27，`M2` 播报准确、焦点同步、藏文行清晰）** 及 **macOS 桌面端藏文 IME 输入与深叠加渲染截图（`spikes/evidence/macos-tibetan-ime-sheet.png`）** 均验证通过。
- **Windows 11 `WebView2` + NVDA `2026.3` 实机通过（2026-12-27，Build `22631` / RTX 3060 / `WebView2 159.0.4402.78`）**：1M×18 CSV 加载 **`163.54 ms`**，10 s 连续快速滚动 **`144.06 FPS`**（`1,441` 帧、`60,522` 行、`p50 = 6.9 ms` / **`p95 = 7.1 ms`** / `max = 7.3 ms`、**`0` 帧超 `16.7 ms`**），LRU 命中率 **`99.85%`**（`5,751` 瓦片预取），单瓦片 RTT **`Channel p95 = 2 ms` / JSON `p95 = 1 ms`**，藏文行高 **`34px`**（目视渲染清晰无裁切），ARIA `role="grid"` DOM（25 挂载行）与 **NVDA `2026.3` 人工读屏（`M2` 坐标/数值/公式播报准确、焦点同步）** 均验证通过。
- **Ubuntu 24.04.5 LTS `WebKitGTK 4.1 2.52.6` 实机通过（2026-12-28，Intel HD Graphics 630）**：初轮原型 `Channel`（`RFTL v1` `19,580 B`）测得 `48.52 FPS / p95 = 30 ms`；切换为 **`RF_TILE_V2`（`10,591 B`，`0.648×` JSON）+ `tauri::ipc::Response` 批量预取**复测（CI Run `52264423693` 构建）后，1M×18 CSV 加载 **`384.38 ms`**，单瓦片 RTT **`p95 = 2 ms` / `mean = 1.42 ms`**，10 s 连续快速滚动 **`59.96 FPS`**（`601` 帧、`mean = 16.664 ms` / `p50 = 17 ms` / **`p95 = 23 ms`** / `p99 = 25 ms`，仅 `4` 帧超 `25 ms`），LRU 命中率 **`100.0%`**（`27,327 hits / 0 misses`），藏文行高 **`34px`**，ARIA `role="grid"`（25 挂载行、`M2` 标签准确）全部通过（CI `xvfb-run` 对照同步提升至 `65.86 FPS / p95 = 19 ms / 0 帧超 25 ms`）。
- **结论**：macOS / Windows 11 / Ubuntu 24.04 三平台滚帧、RTT、LRU、VoiceOver/NVDA 读屏与藏文行高门禁全部通过，正式转为 **`Accepted`**（Phase 2 桌面端已沿用 `RF_TILE_V2` + `tauri::ipc::Response`）。

---

<a id="adr-0009"></a>
## ADR-0009：主题 Token 可访问性 CI 门禁（WCAG 2.x AA · 64 项/主题共 512 项）

- **状态**：Accepted · **日期**：2026-12-25

### 背景
多主题办公软件极易在浅色暖调表面、半透明强调胶囊、浅色纸张卡片与暗色省墨打印交界处产生低对比度盲区，单靠人工肉眼审阅无法防止回归。

### 决策
1. **单一数据源（SSOT）与职责拆分**：[`assets/themes/tokens.json`](../assets/themes/tokens.json) 为唯一事实源，由 [`scripts/build_tokens.py`](../scripts/build_tokens.py) 统一生成 `tokens.css`（同时输出 `:root[data-theme]` 与 `[data-rf-theme]`）、`tokens.typ` 并同步 `docs/prototypes/*.html` 内嵌主题块（CI `--check` 防漂移）：
   - `--rf-accent` / `--rf-fmt-*` / `--rf-chart-*` 严格限定为**填充、圆点或图形色**，严禁用于文字 `color`、SVG `<text fill>` 或无底色活跃选中框；
   - `--rf-accent-text` 专用于强调文字、链接、图标与高对比活跃边框；`--rf-on-accent` 专用于主按钮填充上的文字；
   - `--rf-border-control` 专用于输入框/按钮等交互控件边界（`≥ 3.0:1`），`--rf-border-subtle` 仅作装饰性分隔线；
   - `--rf-topbar-mcp-bg` / `--rf-topbar-mcp-fg` 仅用于顶栏胶囊（旧名 `--rf-mcp-*` 保留别名至 v2.0）。
2. **自动化 CI 硬门禁（[`scripts/check_contrast.py`](../scripts/check_contrast.py)，每套主题 64 项 × 8 = 512 项数值检查 + HTML 静态扫描）**：

| 校验维度 | 硬性阈值 |
|---|---|
| `textPrimary` / `textSecondary` / `accentText` 置于 `bgCanvas`、`bgSidebar`、`bgElevated` 及其上的 `accentSoft` 半透明胶囊 | **≥ 4.5:1** |
| `diffAddFg` / `diffDelFg` 置于各自 Diff 底色（叠加 `bgElevated`）以及直接置于三种表面 | **≥ 4.5:1** |
| `topbarText` on `topbarBg`；`onAccent` on `accent`；`topbarMcpFg` on `topbarMcpBg` over `topbarBg`；`paperInk` / `paperMuted` on `paperBg` | **≥ 4.5:1** |
| `borderControl` 与 `fmtDoc` / `fmtSheet` / `fmtDeck` 置于三种表面 | **≥ 3.0:1**（WCAG 1.4.11） |
| `chart[0..5]` 置于 `bgElevated`、`bgCanvas` 及 `paperBg`（暗色主题在浅色纸面/省墨打印时自动作用域映射至 `lapis-sand`） | **≥ 3.0:1**（WCAG 1.4.11） |
| `chart[0..5]` 任意两色 CIE76 ΔE（正常视觉 / Protanopia & Deuteranopia 严重度 1.0 模拟） | **≥ 10.0** / **≥ 8.0** |
| `docs/prototypes/*.html` 静态扫描：非文本色或动态 `var(${...})` 用作文字色、活跃框误用 `--rf-accent`、`< 12px` 字号、缺失 `tablist/tab` 或弹窗/放映缺失 `role="dialog" aria-modal="true"` | **0 违规** |

---

<a id="adr-0010"></a>
## ADR-0010：MCP / IPC 与工作区安全沙箱加固

- **状态**：Accepted · **日期**：2026-12-25

### 背景
本地办公 MCP 引擎直接连接外部不可信文档、CSV/XLSX 数据与大模型 Agent，面临六类核心攻击面：① SQL 表函数绕过沙箱读取任意系统文件；② 恶意 Git 仓库通过 `.raben/workspace.toml`、`.mcp.json` 或外部 `[mounts]` 诱导越权落盘/越界读取，或借提示词注入篡改 `.git/hooks` / IDE 配置触发 RCE；③ 恶意 `.xlsx` 利用外部 URL / UNC / DDE 公式外传数据或注入公式；④ Loopback HTTP DNS rebinding 与工作区同步盘泄露 IPC 令牌 / Unix Socket 符号链接抢占；⑤ 导出 HTML/SVG/PDF 携带脚本或 `TypstWorld` `#read` 越界读取；⑥ 云端大模型在探查敏感 CSV 时接触客户明文 PII。

### 决策
1. **Workspace Trust 与控制路径铁幕（[契约 01 §1.2–§1.4](./contracts/01-storage-and-formula-contract.md)）**：
   - 对于 `raben mcp` 服务进程，**无论 `auto` 来自 `workspace.toml` 还是命令行 `--write-mode auto`**，只要工作区未记录在本机私有 `trusted_workspaces.json`（`0600`）中，一律强制降级为 `review` 并输出 `W_UNTRUSTED_AUTO_POLICY_DOWNGRADED`；
   - `workspace.toml` `[mounts]` 指向工作区外路径时必须获本机 `trusted_workspaces.json` 显式挂载授权（`raben trust add <dir> --allow-mount <alias>=<abs_path>`），否则默认忽略并返回 `W_UNTRUSTED_MOUNT_IGNORED`；MCP `roots/list` 强制拦截 `/`、裸 `$HOME`、`~/.ssh`、`~/.aws`、`~/.gnupg`、`~/.config/raben` 等敏感目录，且全部挂载点永久只读；
   - **受保护控制路径写入/删除黑名单**：外部工具无条件禁止写入或删除工作区内的 `.git/**`、`.raben/**`（`meta/` 仅由内核类型化操作内部序列化）、`.mcp.json`、`.gitattributes`、`.gitignore`、`.cursor/**`、`.claude/**`、`.vscode/**`、`.github/**`，违者返回 `ERR_PATH_ESCAPE`（`protected_control_path`）；
   - **Zero-PII 零样本脱敏画像**：`workspace.toml` `[privacy]` 支持 `allow_sample_rows = false` 与 `redact_columns` 通配符掩码（`"[REDACTED]"`），阻断敏感样本行出境。
2. **SQL AST 白名单与类型化 `$param` 绑定（[契约 02 §2.3](./contracts/02-mcp-changeset-ipc-contract.md)）**：`sqlparser` 解析单条只读 `Query`，仅允许引用经路径沙箱注册的表别名，禁止一切表函数（`read_csv` 等）与无条件 `CROSS JOIN`；`$param` 占位符仅在 AST 层绑定为类型化标量字面量。
3. **`.xlsx` 外链/DDE 公式隔离与防注入（[契约 01 §4.2](./contracts/01-storage-and-formula-contract.md)）**：导入 `.xlsx` 时含 URL / UNC / DDE / `WEBSERVICE` 等危险公式一律隔离至 `disabled_formulas` 并附 `W_ACTIVE_CONTENT`；导出 `.xlsx` 时非公式的 `=+-@` 普通文本强制以 `write_string` 字符串写出。
4. **Loopback HTTP 与外置 IPC 防符号链接劫持（[契约 02 §2.1 / §4](./contracts/02-mcp-changeset-ipc-contract.md)）**：`--http` 仅绑 `127.0.0.1`/`::1`，强校验随机 32 字节 Bearer、`Origin` 白名单与 `Host` 头；IPC 令牌外置于用户私有运行时目录（`0700` 父目录 `lstat` 核验 `euid` + `O_CREAT|O_EXCL|O_NOFOLLOW` 原子写入）。
5. **HTML/SVG/PDF 净化断网与审阅可见性（[契约 02 §6](./contracts/02-mcp-changeset-ipc-contract.md)、[契约 03 §1.4 / §1.6](./contracts/03-pipeline-i18n-shipping-contract.md)）**：Diff UI 高亮零宽/双向控制符、脚本与外链，`changeset_discard` 的 `actor` 仅防误操作（`Accept` 永远只属于人类）；单文件 HTML 默认剥离脚本、`<svg><foreignObject>` 与外链 CSS `url()` 并注入 `default-src 'none'` CSP（`raben://changeset/{id}/preview/{op_id}` 即使对 `--allow-scripts` 暂存产物亦无条件剥离脚本）；`deck export-pdf` 先将沙箱内合法相对资源内联为 `data:` URI 再净化，并叠加 Chromium `--block-new-web-contents --host-resolver-rules="MAP * ~NOTFOUND , EXCLUDE 127.0.0.1"` 套接字级断网。

---

<a id="adr-0011"></a>
## ADR-0011：品牌化导出分层 —— 开源页眉页脚原语 + Pro Brand Kit

- **状态**：Accepted · **日期**：2026-12-25

### 背景
企业买家的核心付费驱动力之一是“对外汇报一键套用公司品牌规范”，但架构同时必须坚守两条铁律：① 开源内核 `raben-core` 零商业授权判断、零水印逻辑；② Free 版单文件导出永久免费无强制水印。

### 决策
1. **两层清晰解耦**：
   - **开源页眉页脚原语（`raben-core`，Phase 1.5，Free & CLI 可用）**：支持 Frontmatter `page.header` / `page.footer`（单字符串或 `{ left, center, right }`，`{{title}}` / `{{author}}` / `{{section}}` / `{{date}}` / `{{page}}` / `{{total_pages}}`）及 `page.logo` 单张本地 Logo，HTML / Typst PDF / DOCX 三端一致。
   - **Pro Brand Kit（`apps/desktop`，Phase 2.0，经 `trait BrandProvider` 注入）**：多套企业品牌档案、浅/深色双版 Logo、品牌主色对比度自动适配、4 款正式封面模板、法务页脚、斜纹 Logo 水印与一键跨格式/批量套用。
2. **无授权污染的内核 Trait 接口**：
   ```rust
   /// raben-core 仅消费已解析的品牌排版参数，不含任何 License 校验逻辑。
   pub trait BrandProvider: Send + Sync {
       fn resolve(&self, ctx: &ExportContext) -> Option<ResolvedBrand>;
   }
   ```
3. **存储隔离与可访问性自动推导**：品牌档案存放于系统应用数据目录 `<app_data>/brand-kits/<id>/brand.json`（不污染工作区 Git，`.raben/workspace.toml` 仅记 `[brand] kit = "<id>"`）；品牌主色替换 `accent` 时自动按 [ADR-0009](#adr-0009) 规则推导满足 `≥ 4.5:1` 的 `accentText` 与 `onAccent` 并在 UI 明示调整后色值；Free 用户可完整打开面板编辑与实时预览（Soft Gate）。

---

<a id="adr-0012"></a>
## ADR-0012：藏文（`bo`）内容一等支持与藏文界面本地化解耦

- **状态**：Accepted · **日期**：2026-12-25

### 背景
藏文界面菜单翻译（`locales/bo.json`）与藏文文档/表格内容处理是两件性质完全不同的工程：许多藏文母语办公用户日常使用中文或英文系统界面，但对藏文深叠加音节渲染、输入法光标移动、音节换行、基字排序及 PDF 文本无损复制有刚性需求，且涉及底层索引与字体打包，不能拖到后期返工。

### 决策
1. **藏文内容支持 = 一等公民，随各阶段核心功能同期交付**（由文本内含 `U+0F00–U+0FFF` 藏文字符或 `lang="bo"` 自动触发，与当前 UI 界面语言无关）：
   - **Phase 1**：正文零正规化改写（NFC 仅作用于搜索索引、文件名映射与 Markdown Slug，且 Slug 正则强制保留 `\p{L}\p{M}\p{N}` 组合元音/下加字与音节符 tsheg `་`）；藏文数字 `༠–༩` 默认按文本处理不强转数值；
   - **Phase 1.5**：CLI 与桌面安装包内嵌完整藏文区段 OFL 字体（保留全部 GSUB/GPOS 表，HTML 子集化裁剪时保留叠加闭包）；遵循 tsheg `་` 音节断行；Typst PDF 具备精确 `ToUnicode` 可复制文本层；支持 ICU4X `collation = "bo"` 基字排序；
   - **Phase 2.0**：CodeMirror 6 与系统藏文输入法组合态兼容、字素簇光标/删除、正文 `line-height: 1.7` 与 Sheet 网格自适应行高（最小 `32px` + `1.08×` 光学字号补偿）；
   - **Phase 2.1+**：TipTap 可视编辑与纯 Rust `.docx` 复杂文种（`w:cs` / `w:szCs` / `w:lang w:bidi="bo-CN"`）同期交付。
2. **藏文界面翻译解耦**：`locales/bo.json` 后续按母语译者资源补充，不阻塞功能排期（缺失键优先回退 `zh-CN` 再回退 `en`）。
3. **母语排版验收**：Spike S3 对比 Noto Sans Tibetan 与乌金体衬线字体（Noto Serif Tibetan / Jomolhari），发布前经 1–2 位母语用户审定样张。**Phase 0 实测倾向**：Spike S3 实测 `Jomolhari-Regular.ttf`（OFL-1.1，~`2.2 MB`，较 `NotoSerifTibetan` 增量 `+1.6 MB` 仍稳落 `55 MB` 上限内）在 Typst `0.15.1` + `pdftotext` 下 **`ToUnicode` 严格逐字 `100%` 匹配**（`NotoSerifTibetan` 存在元音后插空格与孤立组合标记重复）；待轨道 B 1–2 位母语评审签收后固化默认字体。

---

<a id="adr-0013"></a>
## ADR-0013：桌面端保持独立 `externalBin` 双二进制与分形态安装包体积门禁

- **状态**：Accepted · **日期**：2026-12-28

### 背景
Phase 2.0 `desktop-release.yml`（Run `52288630872`）首次三平台真实 `tauri build` 实测表明，桌面安装包内同时包含静态链接 `raben-core`（Polars + Typst + `Jomolhari-Regular.ttf`）的 `rabenfolio-desktop` 主程序与独立 `externalBin` `raben` CLI 后，实测压缩体积为：
- Windows `arm64`：NSIS `32.72 MiB` / MSI `48.60 MiB`；
- Windows `x64`：NSIS `35.03 MiB` / MSI `50.50 MiB`；
- Linux `x64`：`.deb` `52.54 MiB` / `.AppImage` `122.61 MiB`（含 GTK/WebKit 运行时库）。

若改为 Multi-Call 单二进制虽可将单架构安装包压至 `~26 MiB`，但会牺牲 `raben` 零 GUI 依赖冷启动与 Windows 原生 `console` 子系统终端体验，并增加跨层耦合。

### 决策
1. **保持独立 `externalBin` 双二进制架构**（严守 `ADR-0001` 与契约 03 §4.2）：开源无头 `raben` CLI 与闭源桌面主程序维持物理进程隔离，优先保障 AI Agent / MCP 启动速度、无头环境兼容性与 Windows 原生终端体验。
2. **分形态桌面安装包体积门禁**（更新契约 03 §2.2 桌面端上限，由 [`scripts/verify_release_artifacts.py`](../scripts/verify_release_artifacts.py) 强制执行）：
   - 单架构原生安装包（`.msi` / `.exe` / `.deb` / 单架构 `.dmg`）：Stretch `≤ 45 MiB`，Ceiling **`≤ 60 MiB`**；
   - macOS Universal `.dmg`（`arm64 + x64` 双架构）：Ceiling **`≤ 110 MiB`**；
   - Linux `.AppImage`（自包含运行时库）：Ceiling **`≤ 140 MiB`**。

---

## 新增 ADR 模板

```markdown
## ADR-NNNN：决策标题
- **状态**：Proposed 🧪 | Accepted | Superseded by ADR-XXXX · **日期**：YYYY-MM-DD
### 背景
### 决策
### 备选方案
### 后果与验证
```
