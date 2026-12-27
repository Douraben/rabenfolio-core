# RabenFolio 开发实施方案 v1.1（Phase 0 技术 Spike + Phase 1 开源 MCP 引擎）

> **基线版本**：`v1.1（对齐 Architecture & Contracts v1.0 · Option A 无缝分期）`  
> **执行指引（Agentic / 工程执行）**：本方案按独立可验证的任务包（Task）编排，采用 TDD 与契约门禁驱动；每项任务均标明文件边界、消费/产出接口、具体测试断言与验收命令。待办项使用 `- [ ]` 复选框追踪。本修订在不修改任何封版契约（`docs/contracts/01..04-*.md`）与 `docs/adr.md` 的前提下，通过 **Option A** 完成全部 7 处设计衔接补齐。

**Goal（目标）**：在 2 周内通过独立 `spikes/` 目录完成 Phase 0 四项量化消险与四合一单二进制体积验证并收口 4 份 `Proposed 🧪` ADR；随后在 6 周内完成 Phase 1 纯开源无头 Rust Office MCP 引擎（`raben-core` / `raben-cli` / `raben-mcp`）的研发、安全契约验证、`wasm32` 双特性门禁与 CI 单向开源镜像上线，并为 Phase 1.5 与 Phase 2.0 预留稳定的 Trait 与目录边界。

**Architecture（架构路径）**：采用私有 Monorepo 单主干 + 双 Cargo Workspace 隔离架构。根 `Cargo.toml` 仅包含纯开源 `crates/*`（零 GUI、零授权/水印逻辑），外部第三方重型引擎（Polars/DataFusion、Typst、SQL 解析器）全部封装在 `raben-core` 内部适配层中，严禁将其类型泄露到公共 API；所有多文件写入统一走四阶段崩溃可恢复 `commit.journal` 与 `(数据文件, Sidecar)` 原子配对。按 **Option A**，Phase 1 在零改契约的前提下先行交付 `doc_md,formula` 双 feature 骨架（基础 A1 标量求值）与 `pipeline/html_minimal.rs`（纯净离线单文件 `MD → HTML` 基础编译 + §1.6 脚本净化与 CSP），确保 16 个 MCP 工具、`preview/{op_id}` 与 `wasm32` 门禁端到端闭环。

**Tech Stack（技术栈）**：Rust stable（`rust-toolchain.toml` 前移至 `P0-T0` 统一固定，`MSRV = 固定版本 - 2 minor`，`lto = "fat"`、`codegen-units = 1`、`strip = "symbols"`，Linux `musl` 启用 `mimalloc`）、`polars` + `polars-sql`（备选 DataFusion）、`sqlparser`、`comrak`、`calamine`、`blake3` + `zstd` + FastCDC、`serde`、`proptest`、`insta`、`criterion`、`cargo-fuzz`；Phase 0 S2/S3 另涉及 Tauri v2 + TypeScript/Canvas 与内嵌 `typst`。

**Spec（权威规格依据）**：
- 主规格书：[`architecture.md`](./architecture.md)（含 [§10 路线图](./architecture.md#10-分阶段交付与商业化分层roadmap--free-vs-pro-boundary) 与 [§13 Phase 0 Spike](./architecture.md#phase-0-spike)）
- 架构决策：[`adr.md`](./adr.md)（`ADR-0001` ~ `ADR-0012`）
- 工程契约：[`01-storage-and-formula-contract.md`](./contracts/01-storage-and-formula-contract.md) · [`02-mcp-changeset-ipc-contract.md`](./contracts/02-mcp-changeset-ipc-contract.md) · [`03-pipeline-i18n-shipping-contract.md`](./contracts/03-pipeline-i18n-shipping-contract.md) · [`04-engineering-and-release-contract.md`](./contracts/04-engineering-and-release-contract.md)
- 设计系统与全局规则：[`design-system.md`](./design-system.md) · [`../AGENTS.md`](../AGENTS.md)

---

## 1. Global Constraints（全局工程红线）

以下约束隐式适用于本方案中的每一项任务，任何违反均视为任务未通过：

1. **双 Cargo Workspace 物理隔离**：根 `Cargo.toml` / `Cargo.lock` 仅允许包含开源 `crates/*`（`MIT OR Apache-2.0`），每个开源 crate 必须声明 `exclude = ["../../assets/branding/**"]`；闭源桌面端 `apps/desktop/src-tauri/` 必须是独立 Cargo `[workspace]`（[ADR-0001](./adr.md#adr-0001)）。
2. **内核纯净、零第三方类型泄露与 `wasm32` 双特性**：`raben-core` 零 GUI 依赖、零 License/水印逻辑，公共 API 保持同步、可 FFI 化，且**绝不对外暴露** `polars::*`、`sqlparser::*`、`typst::*` 等第三方类型；从 Phase 1 起 `raben-core` 必须声明 Cargo features `doc_md` 与 `formula`，确保 `cargo build -p raben-core --target wasm32-unknown-unknown --no-default-features --features doc_md,formula` 在 Phase 1 出口通过（[`AGENTS.md`](../AGENTS.md)、[ADR-0001](./adr.md#adr-0001)）。
3. **纯文本磁盘纯净与 `.raben/` 拆分**：磁盘 `.md`/`.csv`/`.html` 始终纯净（`.csv` 只存求值后结果值并保留原编码/BOM/分隔符/`line_ending`）；`.raben/meta/` 仅存确定性键序的声明性语义，易变态（`last_csv_sha256`、`content_fingerprint`、`formula_cache`、`formula-deps.json`）仅存 gitignored `.raben/cache/state/`（[ADR-0002](./adr.md#adr-0002)）。
4. **安全与信任不可绕过**：`raben mcp` 未经本机 `trusted_workspaces.json`（`0600`）授权一律将 `auto` 降级为 `review`（`W_UNTRUSTED_AUTO_POLICY_DOWNGRADED`）；未授权外部 `[mounts]` 一律忽略（`W_UNTRUSTED_MOUNT_IGNORED`）；受保护控制路径（`.git/**`、`.raben/**`、`.mcp.json`、`.gitattributes`、`.gitignore`、`.cursor/**`、`.claude/**`、`.vscode/**`、`.github/**`）无条件拒绝写入/删除（`ERR_PATH_ESCAPE`）。
5. **稳定协议契约**：全部 16 个 MCP 工具名、参数名、`raben --schema`、27 个错误码与 7 个警告码严格保持稳定英文（[契约 02 §2–§3](./contracts/02-mcp-changeset-ipc-contract.md)）；严禁擅自新增第 28 个错误码。
6. **藏文（`bo`）一等护栏**：绝不对文档/CSV 正文做 NFC 改写（仅索引/Slug 侧 NFC 且正则保留 `\p{L}\p{M}\p{N}`）；藏文数字 `༠–༩` 默认按文本处理（[ADR-0012](./adr.md#adr-0012)）。
7. **供应链与文档门禁**：`cargo-deny` 仅放行 `MIT / Apache-2.0 / BSD / ISC / Zlib / Unicode / OFL`，禁止重复主版本与 `git` 依赖，零运行时外链 CDN、零遥测；涉及 `docs/`、`assets/`、`scripts/` 变更必须通过 `python3 -B scripts/build_tokens.py --check`、`check_contrast.py`、`check_doc_links.py`。
8. **Spike 严格隔离**：Phase 0 原型代码全部存放于 `spikes/<id>/`，**严禁直接合入 `crates/`**。
9. **Schema 演进与未知字段无损保留（[契约 04 §4](./contracts/04-engineering-and-release-contract.md)）**：所有持久化 TOML/JSON 结构（`workspace.toml`、`*.meta.json`、`*.comments.json`、`*.deck.json`、`*.workbook.json`、ChangeSet JSON、`manifest.jsonl`）必须携带整数 `version: u32` 与 `#[serde(flatten)] extra: BTreeMap<String, Value>`（保留未知字段、确定性键序、`2` 空格缩进、每条公式单独一行）；读取到 `version > SELF` 时强制只读打开并禁止降级覆盖；读取到 `version < SELF` 时仅在内存执行向前迁移（如 `derived_columns.expr_sql → legacy_expr_sql`、`anchor.quote → anchor.exact`），并在用户下次显式保存且先写快照后落盘。

---

## 2. Review Focus（高危边界与必测失效模式）

规格隐含但最容易在真实用户环境中引发事故的 5 类高危失效模式，均已强制绑定至对应任务的测试断言：

1. **欧洲 `;` CSV 千分位正则误伤非数值字段**：对 `25.12.2026`（欧洲日期）、`1.2.3`（版本号）、`10.0.0.1`（IPv4）执行千分位点剥离会静默毁坏数据；正则必须严格整格匹配 `^[+-]?\d{1,3}(\.\d{3})+(,\d+)?$` → **绑定至 `P0-T1` 与 `P1-T4`**。
2. **新建文件 TOCTOU 竞态与受保护控制路径逃逸**：`pending` 期间外部新建同名文件，或恶意提示词诱导写入 `.git/hooks/pre-commit`、`.raben/workspace.toml`、工作区外符号链接；必须由 `"absent"` 哨兵与 `canonicalize` + 黑名单 100% 拦截 → **绑定至 `P1-T2` 与 `P1-T6`**。
3. **跨平台 `CRLF/LF` 假阳性漂移 vs 本机原始字节并发**：Windows `autocrlf` 导致 `.md` / `.csv` 换行符变化时，跨机 `section_sha` / `source_sha12` 必须保持一致，而本机 `base_hashes` 仍精确检测字节变化且写回保留原 `line_ending` → **绑定至 `P1-T3` 与 `P1-T4`**。
4. **恶意仓库 `.mcp.json` 提权与外部 `[mounts]` 信息外泄**：克隆未信任仓库时其 `.mcp.json` 携带 `--write-mode auto` 或 `workspace.toml` 挂载 `/etc` / `~/.ssh`，必须自动降级为 `review` 并忽略外部挂载、且 `roots/list` 过滤凭据目录 → **绑定至 `P1-T2` 与 `P1-T7`**。
5. **多文件 `COMMIT` 中途崩溃导致 `(数据文件, .meta.json)` 撕裂**：在 `rename(csv)` 后、`rename(meta.json)` 前进程崩溃，重启后 `RECOVERY` 必须前滚完成剩余 `rename` 并刷新状态，绝不留下半提交状态 → **绑定至 `P1-T6`**。

---

## 3. Target File Structure（目标目录与模块划分）

### 3.1 Phase 0 工具链锚定与独立消险目录（`spikes/`，不进入根 Workspace）

```text
RabenFolio/
├── rust-toolchain.toml               # P0-T0 前移创建：固定 stable 版本（MSRV = 固定版本 - 2 minor）
├── .nvmrc                            # P0-T0 前移创建：固定 Node 22 LTS
└── spikes/
    ├── fixtures/
    │   ├── generate_fixtures.py      # 一键复现 1M×18 CSV、欧洲格式 CSV、三语 MD、藏文语料与公式语料
    │   ├── fonts/                    # 乌金体衬线对比字体（如 Noto Serif Tibetan，下载脚本校验并 gitignore 二进制）
    │   ├── sales_1m.csv              # 生成产物（.gitignore 忽略大文件，保留生成脚本）
    │   ├── europe_semicolon_crlf.csv # ; 分隔 + 1.234,56 + 25.12.2026 + CRLF 对照表
    │   ├── sample-report.md          # 中英藏三语 + 表格 + Mermaid + 200 公式 + 横向插页 + 内联 HTML
    │   ├── tibetan-corpus.md         # 藏文深叠加、梵文转写 ཧཱུྃ、tsheg 断行与长表
    │   └── formula-corpus.csv        # ≥ 500 条真实 Excel 导出兼容语料
    ├── s1-polars/                    # Polars + polars-sql + sqlparser + mimalloc 原型
    ├── s1-datafusion/                # DataFusion 对照原型
    ├── s1-report.md                  # ADR-0003 量化报告
    ├── s2-grid/                      # Tauri v2 + Channel 二进制帧 + Canvas 64×32 + ARIA 镜像
    ├── s2-report.md                  # ADR-0008 量化报告
    ├── s3-typst/                     # 内嵌 Typst + TypstWorld 沙箱 + LaTeX→Typst + 藏文排版
    ├── s3-combined-envelope/         # 四合一 fat-LTO 单二进制体积实测（Polars + Typst + ICU4X bo + 藏文字体）
    ├── s3-report.md                  # ADR-0004 / ADR-0012 量化报告（含合编体积结果）
    ├── s4-formula/                   # 21 函数标量解释器 + Polars 下推 proptest + 跨表级联/冻结
    └── s4-report.md                  # ADR-0005 量化报告
```

### 3.2 Phase 1 开源双 Workspace 目录（根 `Cargo.toml` 仅含 `crates/*`）

```text
RabenFolio/
├── rust-toolchain.toml               # 已在 P0-T0 创建固定
├── .nvmrc                            # 已在 P0-T0 创建固定
├── deny.toml                         # cargo-deny 许可证白名单、禁重复主版本、禁 git 依赖
├── Cargo.toml                        # 纯开源 [workspace]：仅 members = ["crates/*"]
├── Cargo.lock                        # 纯开源 Lockfile
├── fuzz/                             # 独立 [workspace] cargo-fuzz 目标（csv_sniffer / a1_formula_parser / md_section_locator / html_patch_selector，隔离于根 Cargo.lock）
├── .github/workflows/
│   ├── design-gates.yml              # 已有：Token / WCAG AA / 链接与 SVG ID 门禁
│   ├── rust-ci.yml                   # 新增：Linux/macOS/Windows 矩阵、MSRV、wasm32、deny、audit
│   ├── fuzz-nightly.yml              # 新增：每晚短时 cargo-fuzz 作业
│   └── open-core-mirror.yml          # 新增：白名单单向镜像 + 导出树 cargo check --locked 断言
└── crates/
    ├── raben-core/                   # 纯 Rust 无头内核（MIT OR Apache-2.0，exclude assets/branding/**）
    │   ├── benches/
    │   │   └── csv_profile.rs        # criterion 1M 行 profile 性能基准（回退 > 10% 告警）
    │   └── src/
    │       ├── lib.rs                # 公共同步 API + Trait 扩展点（ThemeProvider/BrandProvider/DeliveryHook）
    │       ├── error.rs              # 27 错误码 + 7 警告码 + 统一错误信封 RabenError / Warning
    │       ├── schema.rs             # Schema 版本校验、高版本只读护栏、extra 保留、内存迁移与确定性 JSON 写出
    │       ├── workspace/            # 路径沙箱、受保护控制路径黑名单、Trust、只读 Mounts、.raben/ 初始化、search
    │       ├── doc_md/               # comrak AST、NFC+藏文 Slug、LF section_sha、Patch + outline_delta（wasm32 feature: doc_md）
    │       ├── sheet_csv/            # 11 语编码/分隔符/欧洲千分位嗅探、AnalysisEngine Trait、Zero-PII、SQL AST 沙箱、sidecar
    │       │   └── formula/          # Option A：S4 迁入的纯 Rust A1 解析与基础标量求值骨架（wasm32 feature: formula）
    │       ├── deck_html/            # HTML DOM 摘要、局部 Patch、主动内容扫描器与预览净化
    │       ├── pipeline/             # Option A：html_minimal.rs + generated_tokens.css（build_tokens.py 同步生成，§1.6 CSP）
    │       ├── compat_io/            # Phase 1: calamine .xlsx → .csv（仅值，含 1900 闰年序列日期换算）
    │       ├── snapshot/             # BLAKE3 + FastCDC(>8MiB) + zstd + GC + (数据, Sidecar) 原子配对
    │       ├── changeset/            # 状态机、Staged Overlay LRU 缓存、四阶段 commit.journal、rebase/split、diff.rs
    │       └── tools/                # 统一 ToolRegistry（MCP tools/list 与 raben --schema 同源）
    ├── raben-mcp/                    # MCP Server（2025-06-18 + 2025-03-26 降级、elicitation、stdio + loopback HTTP）
    ├── raben-cli/                    # 单二进制 CLI `raben`（schema/init/trust/md/csv/convert/html/deck/changeset/snapshot/meta/mcp/doctor）
    └── raben-ipc/                    # Phase 1 占位骨架，Phase 1.5 实现（0700 运行时目录 + O_NOFOLLOW + NDJSON）
```

---

## 4. Phase 0 详细实施方案（第 1–2 周 · 量化消险）

> **执行顺序建议**：在当前 Linux 环境下优先并行完成纯 Rust 无 GUI 阻塞的 **`P0-T0` → `P0-T1 (S1)` + `P0-T2 (S4)`**，再执行 **`P0-T3 (S3 + 四合一合编体积)`** 与 **`P0-T4 (S2)`**；跨平台物理 GPU 真机与藏文母语人工评审按 `P0-T5` 分轨签收。

### Task P0-T0：工具链锚定、依赖补齐与标准基准测试语料（`spikes/fixtures/`）

**Files:**
- Create: `rust-toolchain.toml`（固定当前 stable `rustc` 版本，注释标明 `MSRV = 固定版本 - 2 minor`）
- Create: `.nvmrc`（固定 Node 22 LTS）
- Create: `spikes/fixtures/generate_fixtures.py`
- Create: `spikes/fixtures/europe_semicolon_crlf.csv`
- Create: `spikes/fixtures/sample-report.md`
- Create: `spikes/fixtures/tibetan-corpus.md`
- Create: `spikes/fixtures/formula-corpus.csv`
- Create: `spikes/fixtures/fonts/README.md`（说明 OFL `Noto Serif Tibetan` / `Jomolhari` `.ttf` 下载与 SHA-256 校验方式）
- Modify: `.gitignore`（根 `.gitignore` 已含 `spikes/**/target/`，仅追加 `/spikes/fixtures/sales_1m.csv`、`/spikes/fixtures/fonts/*.ttf` 与 `/spikes/fixtures/fonts/*.otf`）

**Interfaces:**
- Produces: 统一固定的 `rust-toolchain.toml` / `.nvmrc`（防止 Spike 选入破坏 MSRV 的 crate 版本）及可一键复现的标准语料集；`generate_fixtures.py --seed 20261225` 必须生成逐字节确定的 `sales_1m.csv`（1,000,000 行 × 18 列）。

- [x] **Step 1：创建 `rust-toolchain.toml` 与 `.nvmrc` 并补齐 Linux 开发机缺失工具链依赖**
  - Run:
    ```bash
    rustup target add x86_64-unknown-linux-musl wasm32-unknown-unknown
    sudo apt-get update && sudo apt-get install -y musl-tools fonts-noto-core fonts-ddc-uchen xvfb
    ```
  - 说明：Ubuntu 24.04 apt 不含 `fonts-jomolhari`，已改用仓库实有的乌金体包 `fonts-ddc-uchen`；用于 S3 对比的 OFL `Jomolhari` / `Noto Serif Tibetan` `.ttf` 字体按 `spikes/fixtures/fonts/README.md` 的 SHA-256 校验指引暂存至 `spikes/fixtures/fonts/`（字体二进制 gitignore 不入库）。
  - Expected: `rustup target list --installed` 包含 `musl` 与 `wasm32-unknown-unknown`；`fc-list :lang=bo` 命中无衬线 Noto 藏文字体及乌金体衬线字体；`which xvfb-run` 命中。
- [x] **Step 2：编写 `spikes/fixtures/generate_fixtures.py` 及 4 份确定性文本语料**
  - `sales_1m.csv` 覆盖数值、文本、ISO 日期、空值、CJK 与藏文深叠加字段；
  - `europe_semicolon_crlf.csv` 明确包含 `1.234,56`、`-12.345.678,9`、日期 `25.12.2026`、版本 `1.2.3`、IP `10.0.0.1` 且行尾为 `\r\n`；
  - `sample-report.md` 包含中英藏三语、GFM 表格、Mermaid 流程图/时序图、200 条常用 LaTeX 公式、`<!-- page: landscape -->` 与超白名单 `<div style="...">`；
  - `formula-corpus.csv` 覆盖首批 21 个核心函数 ≥ 500 条真实 Excel 导出期望值（含错误传播、空值、负数 `ROUND` half-away-from-zero）；
  - **链接门禁约束**：[`scripts/check_doc_links.py`](../scripts/check_doc_links.py) 会递归扫描除 `.git` / `node_modules` / `target` / `__pycache__` 外的所有 `*.md`（含 `spikes/**/*.md`），因此 `spikes/fixtures/*.md` 内所有相对链接、`#anchor` 与 `<img src="...">` 必须指向 `spikes/fixtures/` 内真实存在的文件/锚点；断链负例统一在测试运行时于临时目录动态生成。
- [x] **Step 3：执行语料生成与完整性自检**
  - Run: `python3 -B spikes/fixtures/generate_fixtures.py --seed 20261225 --verify`
  - Expected: `sales_1m.csv` 行数为 `1,000,001`（含表头）、18 列，SHA-256 两次运行完全一致。

---

### Task P0-T1：Spike S1 — 分析引擎双层体积包络、Linux `musl`/`mimalloc` 与 SQL 沙箱（→ ADR-0003）

**Files:**
- Create: `spikes/s1-polars/Cargo.toml`, `spikes/s1-polars/src/main.rs`, `spikes/s1-polars/src/sql_sandbox.rs`, `spikes/s1-polars/src/eu_csv.rs`
- Create: `spikes/s1-datafusion/Cargo.toml`, `spikes/s1-datafusion/src/main.rs`
- Create: `spikes/s1-bench.sh`
- Create: `spikes/s1-report.md`

**Interfaces:**
- Consumes: `spikes/fixtures/sales_1m.csv`, `spikes/fixtures/europe_semicolon_crlf.csv`
- Produces: `spikes/s1-report.md`（含 Polars vs DataFusion 体积、冷启动、1M 行 `profile`、SQL 兼容率、`musl` 默认 `malloc` vs `mimalloc` 对比表，以及明确的 ADR-0003 选型结论）。

- [x] **Step 1：编写 SQL 沙箱与欧洲千分位解析负例/正例测试**
  - 断言 `SELECT * FROM read_csv('/etc/passwd')`、`COPY ...`、`DROP ...` 全部返回 `ERR_SQL_FORBIDDEN_CONSTRUCT`；
  - 按 [契约 02 §2.3](./contracts/02-mcp-changeset-ipc-contract.md) 精确验证 `CROSS JOIN` 规则：默认拒绝无 `ON`/`USING` 的 `CROSS JOIN` 与隐式逗号多表连接（`ERR_SQL_FORBIDDEN_CONSTRUCT`），**仅当两表已知行数乘积 `≤ 1,000,000` 时放行**；
  - 验证 `sql_timeout_ms = 5,000 ms`（超时返回 `ERR_SQL_TIMEOUT`）与 Polars Streaming 内存上限护栏；
  - 断言 `$region` 类型化标量绑定拒绝拼接 SQL 注入片段；
  - 断言 `eu_csv::normalize_cell` 将 `"1.234,56"` 转为 `"1234.56"`，而 `"25.12.2026"`、`"1.2.3"`、`"10.0.0.1"` **原样保留**（Review Focus #1）。
- [x] **Step 2：实现 `s1-polars`（最小 feature + `mimalloc`）与 `s1-datafusion` 对照原型**
  - `Cargo.toml` Release 强制开启 `lto = "fat"`、`codegen-units = 1`、`strip = "symbols"`、`panic = "abort"`。
- [x] **Step 3：执行对比基准并输出 `spikes/s1-report.md`**
  - Run: `bash spikes/s1-bench.sh`
  - 验收决策规则（[ADR-0003](./adr.md#adr-0003)）：
    - 单引擎体积须留出 Typst/ICU4X/藏文字体余量，最终以 `P0-T3` 四合一合编单二进制实测为准（CLI ≤ 35 MB 拉伸 / ≤ 55 MB 上限）；
    - 冷启动 `--version ≤ 80 ms`，1M × 18 列 `profile ≤ 2 s`，SQL 兼容语料 ≥ 95%，安全负例 100% 拦截；
    - 若 Polars 在 `P0-T3` 合编中超出 55 MB 工程上限或 SQL 兼容率 < 95%，在报告中正式建议切换 DataFusion。

---

### Task P0-T2：Spike S4 — Excel 21 函数权威语义、Polars 下推与跨表级联/易失冻结（→ ADR-0005）

**Files:**
- Create: `spikes/s4-formula/Cargo.toml`
- Create: `spikes/s4-formula/src/parser.rs`, `src/eval_scalar.rs`, `src/pushdown.rs`, `src/cascade.rs`
- Create: `spikes/s4-formula/tests/excel_corpus.rs`, `tests/proptest_pushdown.rs`
- Create: `spikes/s4-report.md`

**Interfaces:**
- Consumes: `spikes/fixtures/formula-corpus.csv`, `spikes/fixtures/sales_1m.csv`
- Produces: `spikes/s4-report.md`（500+ Excel 语料通过率、10 万样本 `proptest` 零差异证明、1M 行整列下推耗时、`row_key` 重定位与 `TODAY()/NOW()` 冻结验证表）。

- [x] **Step 1：编写兼容语料与 `proptest` 差分测试**
  - 首批 21 函数在 `formula-corpus.csv` 上逐条比对标量结果（含十进制 half-away-from-zero 舍入与错误码传播）；
  - `proptest` 对 `SUM / AVERAGE / COUNT / IF / ROUND` 生成 100,000 组含空值、文本、错误码的随机样本，断言标量结果与 Polars 下推结果**零差异**；
  - 编写外部插入/删除/排序行后 `row_key` 锚定重定位测试、跨 CSV `formula-deps.json` 拓扑级联与循环引用 `ERR_FORMULA_CYCLE` 测试、以及只读打开/缓存重建时 `TODAY()/NOW()` 零 diff 冻结测试。
- [x] **Step 2：实现标量解释器、白名单下推路径与级联原型**
- [x] **Step 3：运行全部测试与 1M 行基准并撰写 `spikes/s4-report.md`**
  - Run: `cargo test --manifest-path spikes/s4-formula/Cargo.toml --release`
  - Expected: Excel 兼容语料 100% 通过；10 万样本差分 0 失败；1M 行整列 `=[@a]*[@b]` 下推耗时 `≤ 1 s`。

---

### Task P0-T3：Spike S3 — 内嵌 Typst PDF、沙箱安全、藏文排版与四合一合编体积包络（→ ADR-0004 / ADR-0012）

**Files:**
- Create: `spikes/s3-typst/Cargo.toml`, `spikes/s3-typst/src/world.rs`, `spikes/s3-typst/src/md_to_typst.rs`, `spikes/s3-typst/src/main.rs`
- Create: `spikes/s3-typst/tests/sandbox_and_tibetan.rs`
- Create: `spikes/s3-combined-envelope/Cargo.toml`, `spikes/s3-combined-envelope/src/main.rs`
- Create: `spikes/s3-report.md`

**Interfaces:**
- Consumes: `spikes/fixtures/sample-report.md`, `spikes/fixtures/tibetan-corpus.md`, `spikes/fixtures/fonts/*`, `assets/themes/tokens.typ`, `P0-T1` 选定的分析引擎最小 feature 集
- Produces: `spikes/s3-report.md`（20 页渲染耗时、200 条公式转换率、Mermaid 渲染器评测、藏文 `ToUnicode` 逐字符提取比对、Noto Sans Tibetan vs 乌金体衬线样张、**四合一 fat-LTO 单二进制去重实测体积**及母语评审待签记录位）。

- [x] **Step 1：编写 `TypstWorld` 沙箱与藏文排版断言测试**
  - 断言 `#read("../../etc/passwd")` 与越界符号链接触发 `ERR_TYPST_SANDBOX_VIOLATION`；
  - 断言超过 `15 s` 或 `2,000` 页硬限中止；
  - 断言 Markdown 单元格含 `#`、`$`、`@`、`\` 等字符被安全转义，不触发 Typst 脚本注入；
  - 断言 `<!-- page: landscape -->` 生成横向页、超白名单 `<div style="...">` 降级并输出 `W_RAW_HTML_DEGRADED`、藏文标题 Slug 保留 `\p{L}\p{M}\p{N}`；
  - 断言 `tibetan-corpus.md` 导出 PDF 后文本提取与原文逐字符 100% 一致（含 `ཧཱུྃ` 等深叠加）。
- [x] **Step 2：实现最小 `TypstWorld`、`md_to_typst` 与 `LaTeX → Typst math` 评测脚本**
- [x] **Step 3：构建 `spikes/s3-combined-envelope/` 实测四合一单二进制体积包络**
  - 同时链接 `polars`（S1 最小 features）+ `typst` + `icu`（`bo` 排序数据）+ `include_bytes!` 完整藏文字体（约 `450 KB`），在 `x86_64-unknown-linux-musl` 目标启用 `mimalloc`、`lto = "fat"`、`codegen-units = 1`、`strip = "symbols"`、`panic = "abort"`；
  - Run: `cargo build --manifest-path spikes/s3-combined-envelope/Cargo.toml --release --target x86_64-unknown-linux-musl`
  - Expected: 去重后的真实单二进制体积 `≤ 35 MB`（理想拉伸）/ `≤ 55 MB`（工程上限，[契约 03 §2.2](./contracts/03-pipeline-i18n-shipping-contract.md)）；若超出 `55 MB`，回溯 `P0-T1` 评估切换 DataFusion。
- [x] **Step 4：运行全部评测并汇总 `spikes/s3-report.md`**
  - Expected: 20 页渲染 `≤ 1.5 s`；200 条公式直转率 `≥ 90%`（其余 100% 回退 SVG）；`ToUnicode` 提取 100% 一致；输出 Noto Sans Tibetan vs 乌金体衬线对比样张供母语评审。

---

### Task P0-T4：Spike S2 — Tauri v2 `Channel` 二进制帧 + Canvas 虚拟网格 + ARIA 镜像（→ ADR-0008）

**Files:**
- Create: `spikes/s2-grid/src-tauri/Cargo.toml`, `spikes/s2-grid/src-tauri/src/main.rs`
- Create: `spikes/s2-grid/src/canvas-grid.ts`, `spikes/s2-grid/src/aria-mirror.ts`
- Create: `spikes/s2-report.md`

**Interfaces:**
- Consumes: `spikes/fixtures/sales_1m.csv`
- Produces: `spikes/s2-report.md`（JSON `invoke` vs `Channel` 二进制列式帧对比、Linux 无头功能验证与物理真机 `p50/p95/p99` 10s 滚动帧时间、单瓦片往返耗时、藏文 `≥ 32px` 行高与 IME 截图、VoiceOver/NVDA 核对单）。

- [x] **Step 1：安装 Linux WebKitGTK 系统库（若在 Linux VM 构建）并初始化 Tauri v2 最小壳**
  - Run: `sudo apt-get install -y libwebkit2gtk-4.1-dev libgtk-3-dev librsvg2-dev patchelf`
- [x] **Step 2：实现 `64×32` 瓦片 `Channel` 二进制帧推送、方向 `±2` 屏预取与前端 LRU 缓存 + 视觉隐藏 ARIA `role="grid"` 镜像**
- [ ] **Step 3：分轨验证（macOS `WKWebView` 实机已完成 · 待 Windows `WebView2` / Linux `WebKitGTK` 与读屏签收）**
  - **Linux 云端 VM / 无头 CI**：通过 `xvfb-run` 验证 `Channel` 二进制帧解码正确性、单瓦片往返、LRU 缓存与 ARIA `role="grid"` DOM 属性（注：软件渲染帧率仅作功能参考，不替代 GPU 桌面基线）；
  - **物理真机 / 三平台 Runner**（`macOS M1 WKWebView`、`Windows 11 WebView2`、`Ubuntu 24.04 WebKitGTK`）：采集 10s 滚动 `p95`（macOS/Windows `≤ 16.7 ms`，Linux WebKitGTK `≤ 25 ms`，单瓦片 RTT `≤ 4 ms`），并完成 VoiceOver / NVDA 读屏与藏文 IME 截图核对，写入 `spikes/s2-report.md`。

---

### Task P0-T5：Phase 0 分轨出口评审与 ADR 定稿

**Files:**
- Modify: `docs/adr.md`（更新 `ADR-0003` / `0004` / `0005` / `0008` 状态为 `Accepted` 或新增 `Superseded` ADR，及 `ADR-0012` 默认藏文字体结论）
- Modify: `docs/architecture.md`, `docs/contracts/01-storage-and-formula-contract.md`, `docs/contracts/03-pipeline-i18n-shipping-contract.md`（仅在对应门禁签收后移除/固化 `🧪` 标记）

- [x] **Step 1：分轨核验自动化门禁与物理/人工签收项（轨道 A 已完成 · 轨道 B 待签收）**
  - **轨道 A（自动化门禁 · 已通过）**：`s1-report.md`、`s4-report.md`、`s3-report.md`（含四合一合编 `opt-level = "z"` = `49.91 MB`）及 `s2-report.md`（macOS Apple M5 Max `WKWebView` 实机 `60.04 FPS` / `p95 = 1 ms` RTT / ARIA DOM / `34px` 藏文行高）全部通过；`ADR-0003` 与 `ADR-0005` 已转为 **`Accepted`**，Phase 1（`raben-core` / `raben-cli` / `raben-mcp`）准入 **GO**。
  - **轨道 B（物理真机与人工签收门禁 · 将 `ADR-0004` / `ADR-0008` / `ADR-0012` 默认字体最终转为 `Accepted` 前必过）**：待完成 Windows 11 `WebView2` / Ubuntu 24.04 `WebKitGTK` 10 s 滚动帧时间与三平台页数对照、VoiceOver / NVDA 读屏、藏文 IME 截图，以及 1–2 位藏文母语用户 `Jomolhari` vs `Noto Serif Tibetan` 样张评审签收。
- [x] **Step 2：复核 Phase 1（6 周）排期与依赖版本清单（锁定不破坏 `rust-toolchain.toml` `rustc 1.100.0` / MSRV `1.98.0` 的 crate 版本）**
  - 已验证基线：`polars-core` / `polars-io` / `polars-lazy` / `polars-sql` / `polars-ops` `0.55.2`（`default-features = false`，禁用伞包与 `polars-stream`）、`sqlparser 0.62`、`mimalloc 3.7.3`（Linux `musl`）、`typst 0.15.1`（Phase 1.5）、`tauri 2.13.1`（Phase 2.0）、`serde 1` / `serde_json 1`；根 Release Profile 基线固定 `opt-level = "z"`。
- [x] **Step 3：运行仓库文档三道门禁**
  - Run:
    ```bash
    python3 -B scripts/build_tokens.py --check
    python3 -B scripts/check_contrast.py
    python3 -B scripts/check_doc_links.py
    ```
  - Expected: 三道命令全部退出码 `0`。

---

## 5. Phase 1 详细实施方案（第 3–8 周 · 开源无头 MCP 引擎）

> **准入条件**：`P0-T5` 轨道 A 全部达标且 `ADR-0003` / `ADR-0005` 完成定稿（若轨道 B 仍在跨平台真机并行收尾，纯无头 `crates/*` 可先行开工，但发布前须完成轨道 B 全部签收）。
> **并行与关键路径**：`P1-T1`（底座）→ `P1-T2`（沙箱与 Trust）为强制串行基座；完成后 **`P1-T3`（Doc）**、**`P1-T4`（Sheet + SQL + Formula 骨架 + XLSX）**、**`P1-T5`（HTML + 最小离线管线 + Workspace 检索）** 可并行推进；随后汇入 **`P1-T6`（Snapshot + ChangeSet 事务与安全 Diff 引擎）** → **`P1-T7`（MCP Server）** + **`P1-T8`（完整 CLI）** → **`P1-T9`（CI 镜像、Fuzz 与宿主 E2E 出口门禁）**。

### Task P1-T1（第 1 周）：双 Workspace 底座、Schema 框架、错误/警告信封与 `ToolRegistry` 骨架

**Files:**
- Create: `deny.toml`, `Cargo.toml`（复用 `P0-T0` 已创建的 `rust-toolchain.toml` 与 `.nvmrc`）
- Create: `crates/raben-core/Cargo.toml`（声明 `[features]` 含 `doc_md` 与 `formula`）, `crates/raben-core/src/lib.rs`, `crates/raben-core/src/error.rs`, `crates/raben-core/src/schema.rs`, `crates/raben-core/src/tools/mod.rs`
- Create: `crates/raben-core/tests/schema_compat.rs`
- Create: `crates/raben-core/tests/fixtures/schema/`（Golden 迁移测试样本：`v0 -> v1`、`v99` 只读高版本与未知字段）
- Create: `crates/raben-cli/Cargo.toml`, `crates/raben-cli/src/main.rs`
- Create: `crates/raben-mcp/Cargo.toml`, `crates/raben-mcp/src/lib.rs`
- Create: `crates/raben-ipc/Cargo.toml`, `crates/raben-ipc/src/lib.rs`
- Create: `.github/workflows/rust-ci.yml`

**Interfaces:**
- Produces:
  - `raben_core::error::{ErrorCode, WarningCode, RabenError, Warning, ErrorEnvelope}`（完整枚举 27 错误码 + 7 警告码，含 `retryable` 与 `i18n_key`）
  - `raben_core::schema::{VersionedDoc, SchemaGuard, serialize_deterministic_json, migrate_in_memory}`（`version: u32`、`#[serde(flatten)] extra: BTreeMap<String, Value>`、`version > SELF` 只读拒绝降级覆盖、2 空格缩进稳定键序写出）
  - `raben_core::tools::{ToolSpec, ToolAnnotations, ToolRegistry}`
  - 预留扩展 Trait：`ThemeProvider`、`BrandProvider`、`DeliveryHook`（空默认实现，零授权逻辑）

- [x] **Step 1：编写错误码、Schema 前向兼容与隔离断言测试**
  - 断言 `ErrorCode::ALL.len() == 27`、`WarningCode::ALL.len() == 7`，序列化名称与 [契约 02 §3](./contracts/02-mcp-changeset-ipc-contract.md) 完全一致；
  - 断言 `schema_compat.rs` 通过 `fixtures/schema/` Golden 用例：未知字段原样保留写回、`version > SELF` 强制返回只读标识且不降级覆写、`version < SELF` 仅在内存迁移（不主动改盘）；
  - 断言 `crates/raben-core/Cargo.toml` 不含任何 GUI/Tauri/Ed25519 依赖，声明 `doc_md` 与 `formula` 两个 feature，且各开源 crate 均含 `exclude = ["../../assets/branding/**"]`。
- [x] **Step 2：初始化纯开源根 `Cargo.toml`、`deny.toml`、`raben-core` 底座与 `.github/workflows/rust-ci.yml`**
  - `.github/workflows/rust-ci.yml` 一律按完整 commit SHA 固定 GitHub Actions，并覆盖 5 项作业：① Linux x64 `fmt` / `clippy -D warnings` / `test`；② 跨平台测试矩阵（`ubuntu-latest` x64、`macos-latest` arm64、`windows-latest` x64）；③ 独立 **MSRV**（`rust-toolchain.toml` 减 2 minor）编译校验 + 导出开源子树 `cargo check --locked`；④ `wasm32-unknown-unknown`（`--no-default-features --features doc_md,formula`）；⑤ `cargo-deny` + `cargo-audit`（PR 与每晚触发）。
- [x] **Step 3：验证构建与门禁**
  - Run: `cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace`
  - Expected: 退出码 `0`。

---

### Task P1-T2（第 1–2 周）：`workspace/` — 路径沙箱、受保护控制路径黑名单、Workspace Trust 与只读 Mounts

**Files:**
- Create: `crates/raben-core/src/workspace/mod.rs`
- Create: `crates/raben-core/src/workspace/config.rs`（`.raben/workspace.toml` 接入 `schema.rs` 版本校验与未知字段保留 + 自动生成 `.raben/.gitignore`）
- Create: `crates/raben-core/src/workspace/sandbox.rs`（`canonicalize` + 根前缀 + 受保护控制路径黑名单）
- Create: `crates/raben-core/src/workspace/trust.rs`（`trusted_workspaces.json` `0600` + `auto→review` 降级）
- Create: `crates/raben-core/src/workspace/mounts.rs`（`[mounts]` 信任门禁 + `roots/list` 凭据目录黑名单）
- Test: `crates/raben-core/tests/workspace_security.rs`

**Interfaces:**
- Consumes: `raben_core::error::*`, `raben_core::schema::*`
- Produces:
  - `Workspace::open(root: &Path, mode: OpenMode) -> Result<(Workspace, Vec<Warning>), RabenError>`
  - `Workspace::resolve_read(&self, virtual_path: &str) -> Result<ResolvedPath, RabenError>`（支持工作区路径与已授权 `@<mount>/...`）
  - `Workspace::resolve_write(&self, rel_path: &str) -> Result<PathBuf, RabenError>`（无条件阻断受保护控制路径与只读挂载点）
  - `TrustStore::add / remove / list / is_trusted / is_mount_allowed`

- [x] **Step 1：编写安全负例测试集（覆盖 Review Focus #2 & #4）**
  - 断言 `../outside.txt`、指向工作区外的符号链接全部报 `ERR_PATH_ESCAPE`；
  - 断言写入/删除 `.git/hooks/pre-commit`、`.raben/workspace.toml`、`.mcp.json`、`.gitattributes`、`.gitignore`、`.cursor/mcp.json`、`.claude/settings.json`、`.vscode/tasks.json`、`.github/workflows/ci.yml` 全部报 `ERR_PATH_ESCAPE`（`details.reason == "protected_control_path"`）；
  - 断言未信任工作区以 `write_policy = "auto"` 或 `--write-mode auto` 打开 `raben mcp` 时强制降级为 `review` 并返回 `W_UNTRUSTED_AUTO_POLICY_DOWNGRADED`；
  - 断言未授权外部 `[mounts]` 被忽略并返回 `W_UNTRUSTED_MOUNT_IGNORED`；`roots/list` 传入 `/`、`$HOME`、`~/.ssh`、`~/.aws`、`~/.gnupg`、`~/.config/raben` 全部被拦截；向只读挂载点写入报 `ERR_WRITE_MODE_READONLY`；
  - 断言 `.raben/.gitignore` 自动生成且仅忽略本地私有目录；`workspace.toml` 含未知字段或高于当前 `version` 时遵循 `schema.rs` 规则。
- [x] **Step 2：实现 `workspace/` 全部模块**
- [x] **Step 3：运行安全测试套件**
  - Run: `cargo test -p raben-core --test workspace_security`
  - Expected: 全部安全断言 PASS。

---

### Task P1-T3（第 2 周）：`doc_md/` — `comrak` 大纲、藏文 Slug、LF 归一化 `section_sha` 与章节 Patch

**Files:**
- Create: `crates/raben-core/src/doc_md/mod.rs`
- Create: `crates/raben-core/src/doc_md/outline.rs`
- Create: `crates/raben-core/src/doc_md/patch.rs`
- Test: `crates/raben-core/tests/doc_md_contract.rs`

**Interfaces:**
- Consumes: `raben_core::error::*`（模块本身零文件系统耦合，接受 `&str` / `&[u8]` 以保证 `wasm32` 编译）
- Produces:
  - `md_get_outline(content: &str) -> OutlineResult`（含 `@frontmatter`、`@preamble`、`h<level>:<slug>#<occ>`、行范围、字数、估算 Token、LF 归一化 `section_sha`）
  - `md_read_section(content: &str, section_id: &str, offset: usize, max_bytes: usize) -> Result<SectionSlice, RabenError>`（硬上限 64 KB）
  - `md_apply_patch(content: &str, req: &MdPatchRequest) -> Result<MdPatchResult, RabenError>`（含 `expected_section_sha` 冲突检测 `ERR_SECTION_CONFLICT` 与 `outline_delta`）

- [x] **Step 1：编写大纲、藏文 Slug、CRLF/LF 跨平台哈希与 Patch 测试（覆盖 Review Focus #3）**
  - 断言同一 Markdown 分别以 `\n` 和 `\r\n` 传入时，`section_sha` **完全一致**，且 `md_apply_patch` 不破坏未改动区域；
  - 断言藏文标题（含 `U+0F71–U+0FBC` 组合标记与 tsheg `་`）生成合法且保留 `\p{L}\p{M}\p{N}` 的 `section_id`，且**不改写原文 NFC**；
  - 断言 `expected_section_sha` 不匹配时报 `ERR_SECTION_CONFLICT`，Patch 成功后返回受影响区域的 `outline_delta`；
  - 断言 `md_read_section` 强制截断不超过 `65536` 字节并返回 `has_more`。
- [x] **Step 2：实现 `doc_md/` 并用 `insta` 锁定大纲 JSON Golden 快照**
- [x] **Step 3：运行单元测试与 `wasm32` 编译校验**
  - Run:
    ```bash
    cargo test -p raben-core --test doc_md_contract
    cargo build -p raben-core --target wasm32-unknown-unknown --no-default-features --features doc_md
    ```
  - Expected: 测试 PASS 且 `wasm32` 构建零错误。

---

### Task P1-T4（第 2–3 周）：`sheet_csv/`、`formula` 基础骨架与 `compat_io/`（Option A）

**Files:**
- Create: `crates/raben-core/src/sheet_csv/mod.rs`
- Create: `crates/raben-core/src/sheet_csv/sniffer.rs`（11 语编码/BOM/`CRLF/LF`/分隔符/欧洲千分位正则）
- Create: `crates/raben-core/src/sheet_csv/engine.rs`（`AnalysisEngine` Trait + Phase 0 选定引擎适配器 + 流式内存上限）
- Create: `crates/raben-core/src/sheet_csv/sql_sandbox.rs`（`sqlparser` AST 白名单 + `$param` 绑定 + `CROSS JOIN` 行数乘积护栏）
- Create: `crates/raben-core/src/sheet_csv/sidecar.rs`（确定性键序 JSON + `schema.rs` 兼容迁移 `expr_sql → legacy_expr_sql` + `.raben/cache/state/` 分离）
- Create: `crates/raben-core/src/sheet_csv/formula/{mod.rs, ast.rs, eval_scalar.rs}`（**Option A**：从 Spike S4 迁入的纯 Rust `wasm32`-clean A1 解析与基础标量求值骨架，受 Cargo feature `formula` 门控）
- Create: `crates/raben-core/src/compat_io/xlsx.rs`（Phase 1 `calamine` `.xlsx → .csv` 仅值导入 + Excel 1900 序列日期换算）
- Create: `crates/raben-core/benches/csv_profile.rs`（`criterion` 1M 行 `profile` 性能基准，回退 `> 10%` 告警）
- Test: `crates/raben-core/tests/sheet_csv_contract.rs`

**Interfaces:**
- Consumes: `Workspace::resolve_read`, `raben_core::error::*`, `raben_core::schema::*`
- Produces:
  - `trait AnalysisEngine`（`profile`、`query_sql`、`transform` — 全部返回 `raben-core` 自有类型，**零 Polars/DataFusion 类型泄露**）
  - `sniff_csv(bytes: &[u8], locale: &str) -> Result<CsvDialect, RabenError>`
  - `validate_and_bind_sql(sql: &str, allowed_tables: &[&str], table_rows: &BTreeMap<&str, u64>, params: &BTreeMap<String, ScalarParam>) -> Result<SanitizedSql, RabenError>`
  - `formula::{parse_a1_formula, eval_scalar_formula}`（支持基础四则/单元格引用与首批核心函数子集，未开放/未知函数返回 `ERR_FORMULA_SYNTAX`，循环引用返回 `ERR_FORMULA_CYCLE`；全量 21 函数、Polars 向量下推、行锚定与跨表 `formula-deps.json` 级联重算于 Phase 1.5 补齐）
  - `xlsx_to_csv(input: &Path, output_dir: &Path, sheet: Option<&str>, bom: bool) -> Result<XlsxImportResult, RabenError>`（Phase 1 保留契约 02 §2.1 全部 5 个 `inputSchema` 参数 `input_path` / `output_path` / `sheet` / `bom` / `changeset_id`，仅开放 `.xlsx → .csv` 方向；其余方向在协议层经 MCP JSON-RPC `-32602 Invalid params` 与 CLI `clap` 参数校验直接拒绝，保持 `raben-core` 领域 `ErrorCode` 严格锁定 27 项）

- [x] **Step 1：编写 11 语编码、欧洲千分位、Zero-PII、SQL 沙箱、基础公式骨架、Schema 迁移与 XLSX 测试（覆盖 Review Focus #1 & #3）**
  - 覆盖 UTF-8 BOM / GB18030 / Shift-JIS / EUC-KR / Windows-1251 / Windows-1252 / 藏文非法字节报错 `ERR_ENCODING_DECODE_FAILED`；
  - 断言欧洲 `;` CSV 中 `1.234,56` 正确识别为数值，而 `25.12.2026` / `1.2.3` / `10.0.0.1` 保持字符串；写回已有文件完整保留原编码/BOM/`line_ending`；
  - 断言藏文数字 `༠–༩` 推断为文本类型而非数值；
  - 断言 `allow_sample_rows = false` 时 `csv_profile` 零样本行出境，`redact_columns = ["*email*"]` 将命中列掩码为 `"[REDACTED]"`；
  - 断言 `sql_sandbox` 拦截表函数、`COPY`/`DROP`/未注册表名、及行数乘积 `> 1,000,000` 的无条件 `CROSS JOIN`（报 `ERR_SQL_FORBIDDEN_CONSTRUCT`），**同时验证行数乘积 `≤ 1,000,000` 的小表 `CROSS JOIN` 可正常放行**；验证 `sql_timeout_ms = 5,000 ms` 返回 `ERR_SQL_TIMEOUT`；支持 `$param` 标量绑定，且 `csv_query_sql` 硬截断 `1,000` 行 / `64 KB`；
  - 断言 `formula` 基础骨架可正确求值基础 A1 `cell_formulas` / `column_formula` 并写入结果值至 `.csv`，循环引用报 `ERR_FORMULA_CYCLE`，未知/Phase 1.5 函数报 `ERR_FORMULA_SYNTAX`；
  - 断言旧版 Sidecar `derived_columns.expr_sql` 经 `schema.rs` 内存迁移为 `legacy_expr_sql`，且 `.comments.json` 旧版 `anchor.quote` 兼容反序列化为 `anchor.exact`；
  - 断言单/多 Sheet `.xlsx` 导出纯值 `.csv`（含多 Sheet `.sheets/` 与 `.workbook.json` 映射），且 **Excel 1900 序列日期 `serial >= 60` 按 `1899-12-30` 基准正确换算为 ISO-8601 字符串**（[契约 01 §6.2](./contracts/01-storage-and-formula-contract.md)）。
- [x] **Step 2：实现 `sheet_csv/`、`sheet_csv/formula/`、`compat_io/xlsx.rs` 与 `benches/csv_profile.rs`**
- [x] **Step 3：运行契约测试、基准编译与 `wasm32` 双特性校验**
  - Run:
    ```bash
    cargo test -p raben-core --test sheet_csv_contract
    cargo build -p raben-core --target wasm32-unknown-unknown --no-default-features --features doc_md,formula
    cargo bench -p raben-core --bench csv_profile -- --noplot --test
    ```
  - Expected: 全部测试 PASS、`wasm32 --features doc_md,formula` 零错误、`criterion` 基准烟雾测试通过。

---

### Task P1-T5（第 3–4 周）：`deck_html/`、`pipeline/html_minimal.rs` 与工作区检索（Option A）

**Files:**
- Modify: `scripts/build_tokens.py`（同步新增只读生成物 `crates/raben-core/src/pipeline/generated_tokens.css` 并纳入 `--check` 防漂移校验，禁止手改）
- Create: `crates/raben-core/src/deck_html/mod.rs`（DOM 摘要与 `data-raben-block` / CSS 选择器 Patch）
- Create: `crates/raben-core/src/deck_html/sanitize.rs`（主动内容扫描 `W_ACTIVE_CONTENT` 与零脚本预览净化器）
- Create: `crates/raben-core/src/pipeline/mod.rs`, `crates/raben-core/src/pipeline/html_minimal.rs`, `crates/raben-core/src/pipeline/generated_tokens.css`（由 `scripts/build_tokens.py` 从 `assets/themes/tokens.json` 自动生成；**Option A**：Phase 1 最小离线单文件 `MD → HTML` 编译器）
- Create: `crates/raben-core/src/workspace/search.rs`（`workspace_list_files` / `workspace_search`）
- Test: `crates/raben-core/tests/html_and_search.rs`

**Interfaces:**
- Consumes: `Workspace::resolve_read`, `Workspace::resolve_write`, `./generated_tokens.css`（由 `scripts/build_tokens.py` 从 `assets/themes/tokens.json` SSOT 同步生成，严禁使用会破坏 `cargo package -p raben-core` 隔离打包的跨目录 `include_str!("../../../../assets/themes/tokens.css")`）
- Produces:
  - `html_inspect_dom(html: &str, selector: Option<&str>, max_depth: usize) -> DomSummary`（硬上限深度 6 / 400 节点）
  - `html_apply_patch(html: &str, target: &HtmlTarget, fragment: &str) -> Result<(String, Vec<Warning>), RabenError>`
  - `strip_scripts_for_preview(html: &str) -> String`（强制移除 `<script>` / `<foreignObject>` / `on*=` / 外链 CSS `url()` 并注入 `default-src 'none'` CSP）
  - `build_minimal_offline_html(md: &str, theme_id: &str) -> Result<(String, Vec<Warning>), RabenError>`（`comrak` HTML + crate 内本地 `include_str!("./generated_tokens.css")` `< 30 KB` + 契约 03 §1.6 净化与 `default-src 'none'` CSP `<meta>`；支撑 Phase 1 `deck_build_and_export(format: "html")` 与 `preview/{op_id}` 端到端闭环）
  - `deck_build_and_export(format: "pdf")` 在 Phase 1 明确复用既有稳定错误码 `ERR_PDF_BROWSER_NOT_FOUND` 返回（`details` 标明完整 Typst Doc/Sheet 与 Chromium 断网 Deck PDF 管线于 Phase 1.5 交付，不新增错误码）
  - `workspace_list_files`（上限 500 条）与 `workspace_search`（上限 50 条 / 16 KB）

- [x] **Step 1：编写 DOM 截断、Patch、最小离线 HTML 编译、主动内容告警与预览净化测试**
  - 断言含 `<script>`、`onclick=`、`<svg><foreignObject>`、外部 `<link rel="stylesheet" href="https://...">` 的 HTML 写入触发 `W_ACTIVE_CONTENT`，且 `strip_scripts_for_preview` 100% 清除并注入 `default-src 'none'` CSP；
  - 断言 `build_minimal_offline_html` 生成单文件离线 HTML 体积 `< 30 KB`、含 `default-src 'none'` CSP 且零外部 URL；
  - 断言 `workspace_list_files` 自动包含已授权 `@<mount>/` 并排除未授权外部挂载与 `.raben/` 内部文件。
- [x] **Step 2：扩展 `scripts/build_tokens.py`（含 `--check`）生成 `generated_tokens.css`，并实现 `deck_html/`、`pipeline/html_minimal.rs` 与 `workspace/search.rs`**
- [x] **Step 3：运行测试与 Token 漂移门禁**
  - Run: `python3 -B scripts/build_tokens.py --check && cargo test -p raben-core --test html_and_search`
  - Expected: 全部 PASS。

---

### Task P1-T6（第 4 周）：`snapshot/` + `changeset/` — 原子快照、FastCDC、四阶段日志与安全 Diff

**Files:**
- Create: `crates/raben-core/src/snapshot/mod.rs`（BLAKE3 + `>8 MiB` FastCDC `1 MiB` 平均块 + zstd + GC + `manifest.jsonl` 末行截断容错 + 配对 `meta_blake3`）
- Create: `crates/raben-core/src/changeset/mod.rs`（状态机 + 接入 `schema.rs` 的 ChangeSet JSON v1）
- Create: `crates/raben-core/src/changeset/overlay.rs`（Staged Overlay 物化缓存 + LRU `2 GiB` 上限 + `>64 MiB` 增量模式）
- Create: `crates/raben-core/src/changeset/journal.rs`（四阶段 `PREPARE → COMMIT → FINALIZE → RECOVERY` + `fd-lock` 分级超时 + SMB/NFS 检测）
- Create: `crates/raben-core/src/changeset/rebase.rs`（`.md` 非重叠章节 Rebase 与 `split` 拆单）
- Create: `crates/raben-core/src/changeset/diff.rs`（零宽/双向控制符高亮标记、主动内容/外链统计、`blob_output` 溯源摘要、大表结构化 Diff）
- Test: `crates/raben-core/tests/changeset_crash_recovery.rs`

**Interfaces:**
- Consumes: `Workspace`, `schema`, `doc_md`, `sheet_csv`, `deck_html`, `pipeline::html_minimal`
- Produces:
  - `SnapshotStore::capture_pair(data_path, meta_path, reason)` / `list(path, limit)` / `restore(snapshot_id)` / `gc()`
  - `ChangeSetManager::create_or_append` / `get_status` / `discard` / `accept` / `reject` / `rebase` / `split` / `recover_incomplete_journals` / `build_diff_view`

- [x] **Step 1：编写事务原子性、FastCDC/GC、网络盘告警、TOCTOU、安全 Diff 与 `proptest` 崩溃注入测试（覆盖 Review Focus #2 & #5）**
  - 断言单文件 `> 8 MiB` 切换 **FastCDC（平均 1 MiB 块）** 去重；快照 GC 严格按 `50` 版本/文件、`2 GiB` 总上限、`7` 天最小保留执行，且**每个文件的最新 1 份快照永不删除**；`manifest.jsonl` 末行截断不导致读取崩溃；
  - 断言新建文件 `base_hashes[path] = "absent"`，若 `pending` 期间外部创建同名文件，`Accept` 返回 `ERR_CHANGESET_STALE`；
  - 断言修改 CSV + Sidecar 时 `(data_file, .meta.json)` 作为同一原子对进入 `base_hashes`、`commit.journal` 与快照 `manifest.jsonl`；
  - 断言 `proptest` 在多文件 `rename` 任意间隙注入崩溃后，重新打开工作区执行 `recover_incomplete_journals` 100% 收敛至完整旧态（PREPARE 回滚）或完整新态（COMMIT 前滚）；
  - 断言只读操作无锁执行前后复核 ChangeSet `rev`；锁超时严格按交互 `3,000 ms` / 维护 `30,000 ms` 返回 `ERR_WORKSPACE_LOCKED`；检测到 SMB/NFS 网络盘输出并发保护降级 `warn`；
  - 断言 `diff.rs` 高亮/标出 `U+200B–U+200F`、`U+202A–U+202E`、`U+2066–U+2069` 零宽与双向控制符、新增脚本/外链数及 `blob_output` 溯源链，并在 CSV 变更 `> 1,000` 行或文件 `> 2 MiB` 时自动切换为**大表结构化 Diff**（Schema 增删改 + Sidecar Diff + 数值 `SUM`/`AVG`/空值率 Δ + 前 100 条差异样本行）；
  - 断言并发追加 `rev` 冲突报 `ERR_CHANGESET_REV_CONFLICT`；修改 `blob_output` 上游输入后该 blob 置 `invalidated: true` 且 `Accept` 报 `ERR_CHANGESET_BLOB_INVALIDATED`；`.md` 非重叠章节外部改动后 `rebase` 成功恢复 `pending`；
  - 断言 1 GB CSV 压测下 `Accept` 写锁实际持有时间 `≤ 200 ms`。
- [x] **Step 2：实现 `snapshot/` 与 `changeset/` 全部模块（含 `diff.rs` 与 `schema.rs` 集成）**
- [x] **Step 3：运行崩溃恢复与属性测试**
  - Run: `cargo test -p raben-core --test changeset_crash_recovery`
  - Expected: 全部单测与 `proptest` 崩溃用例 PASS。

---

### Task P1-T7（第 5 周）：`raben-mcp/` — 16 Tools、2 静态资源、3 动态资源模板、`elicitation` 与安全传输

**Files:**
- Create: `crates/raben-mcp/src/server.rs`（协议协商 `2025-06-18` + `2025-03-26` 降级 + `elicitation/create`）
- Create: `crates/raben-mcp/src/tools.rs`（绑定 `ToolRegistry` 16 工具、`outputSchema`/`structuredContent`/annotations、`readonly` 不注册写工具）
- Create: `crates/raben-mcp/src/resources.rs`（2 静态资源 + 3 RFC 6570 动态资源模板 + `resources/subscribe`）
- Create: `crates/raben-mcp/src/transport_stdio.rs`
- Create: `crates/raben-mcp/src/transport_http.rs`（`127.0.0.1`/`::1` + 32B Bearer + `Origin` + `Host` 校验）
- Test: `crates/raben-mcp/tests/mcp_blackbox_contract.rs`

**Interfaces:**
- Consumes: `raben_core::*`（`Workspace`、`ToolRegistry`、`ChangeSetManager`、`pipeline::html_minimal`）
- Produces: `raben_mcp::run_stdio(opts)`、`raben_mcp::run_http(opts)`

- [x] **Step 1：编写黑盒 JSON-RPC 契约、链式预览与安全测试（覆盖 Review Focus #4）**
  - 校验 `tools/list` 精确暴露 16 个工具（`readonly` 模式下写工具零注册），所有工具均含 `inputSchema`、`outputSchema` 与正确 `annotations`；
  - 校验 2 个静态资源（`raben://workspace/tree`、`raben://changesets/pending`）与 3 个动态模板（`raben://doc/{+path}/outline`、`raben://sheet/{+path}/profile`、`raben://changeset/{id}/preview/{op_id}`）；
  - 端到端链式测试：`csv_propose_transform` → `md_propose_patch` → `deck_build_and_export(format: "html")` → 读取 `raben://changeset/{id}/preview/{op_id}`，断言零脚本并注入 `default-src 'none'` CSP；另断言 `format: "pdf"` 返回 `ERR_PDF_BROWSER_NOT_FOUND`；
  - 校验 **MCP `elicitation/create`（[契约 02 §2.1.1](./contracts/02-mcp-changeset-ipc-contract.md)）**：受信任 `auto` 模式下执行 `file_delete` 或覆盖 `> 1 MB` 文件时触发 `elicitation/create` 确认；协商降级至 `2025-03-26`（无 elicitation）时直接拒绝破坏性操作并提示切换至 `review` 模式；
  - 校验 HTTP 传输拒绝非 loopback 绑定、缺失/错误 Bearer（`401`）、缺失或非法 `Origin`（`403`）、伪造 `Host`（`ERR_HTTP_ORIGIN_FORBIDDEN`），以及 `notifications/progress` / `notifications/cancelled` 响应。
- [x] **Step 2：实现 `raben-mcp/` 全部模块**
- [x] **Step 3：运行黑盒契约测试**
  - Run: `cargo test -p raben-mcp --test mcp_blackbox_contract`
  - Expected: 全部 PASS。

---

### Task P1-T8（第 5–6 周）：`raben-cli/` — `raben` 单二进制、全量业务子命令与安全 Diff 视图

**Files:**
- Create: `crates/raben-cli/src/main.rs`
- Create: `crates/raben-cli/src/commands/{schema,init,trust,md,csv,convert,html,deck,changeset,snapshot,meta,mcp,doctor}.rs`
- Test: `crates/raben-cli/tests/cli_schema_and_flows.rs`

**Interfaces:**
- Consumes: `raben_core::tools::ToolRegistry`, `raben_core::changeset::diff`, `raben_mcp::*`
- Produces: 单二进制可执行文件 `raben`，完整对齐 [主规格书 §8.1](./architecture.md#81-cli-命令设计单二进制-raben) 的 Phase 1 命令集：
  - `raben --schema [subcommand]`、`raben init --agent-skill`、`raben trust add|list|remove`
  - `raben md outline | read | patch`
  - `raben csv profile | query`
  - `raben convert`（Phase 1 仅开放 `.xlsx → .csv`）
  - `raben html tree`
  - `raben deck build`（Phase 1 `format: html` 最小离线构建）
  - `raben changeset list | show <id> | accept <id> | reject <id> | rebase <id> | split <id> --exclude <path>`
  - `raben snapshot list [path] | restore <snapshot_id>`（持 `workspace.lock` 原子恢复 `(data, .meta.json)` 对）
  - `raben meta export --portable <file> | relink [--dry-run]`（含 `mtime` 较新判定与 30 天孤儿 Sidecar 保留）
  - `raben mcp`、`raben doctor [--bundle]`（本地脱敏诊断包，不含文档正文）

- [x] **Step 1：编写 CLI 同源 Schema、全业务命令与审阅安全视图测试**
  - 断言 `raben --schema` 输出的 JSON Schema 与 `raben-mcp` 的 `ToolRegistry` 100% 同源一致，且完整包含 27 错误码 + 7 警告码字典；
  - 断言 `raben init --agent-skill` 生成的 `.mcp.json` 固定包含 `"--write-mode", "review"`；`raben trust add <dir>` 写入 `0600` 权限的 `trusted_workspaces.json`；
  - 端到端验证 `raben md` / `raben csv` / `raben convert` / `raben html tree` / `raben deck build` / `raben snapshot restore` / `raben meta export|relink` / `raben doctor --bundle`（验证诊断包零文档正文泄露）；
  - 验证 `raben changeset show <id>` 高亮零宽/双向控制字符、展示 `blob_output` 溯源链，并在 CSV 变更 `> 1,000` 行或 `> 2 MiB` 时切换输出**大表结构化 Diff**。
- [x] **Step 2：实现 `raben-cli/` 全部 13 个子命令模块**
- [x] **Step 3：运行 CLI 集成测试与 `insta` 快照校验**
  - Run: `cargo test -p raben-cli`
  - Expected: 全部 PASS。

---

### Task P1-T9（第 6 周）：Phase 1 出口门禁、模糊测试、CI 单向开源镜像与多宿主 E2E 验收

**Files:**
- Create: `fuzz/Cargo.toml`（须声明独立 `[workspace]` `members = ["."]`，避免 nightly `libfuzzer-sys` 污染根 `Cargo.toml` / `Cargo.lock`）, `fuzz/fuzz_targets/{csv_sniffer,a1_formula_parser,md_section_locator,html_patch_selector}.rs`
- Create: `.github/workflows/fuzz-nightly.yml`（每晚短时 `cargo-fuzz` 作业，固定 GitHub Actions commit SHA）
- Create: `.github/workflows/open-core-mirror.yml`
- Create: `scripts/verify_open_core_export.sh`
- Create: `crates/raben-mcp/tests/host_e2e_checklist.md`

- [x] **Step 1：编写 4 个 `cargo-fuzz` 目标与 `.github/workflows/fuzz-nightly.yml`**（`fuzz/Cargo.toml` 必须独立 `[workspace]`，与根 Workspace 隔离，避免破坏 stable `cargo clippy --workspace` / `cargo test --workspace`；对齐 [契约 04 §2–§3](./contracts/04-engineering-and-release-contract.md)）
- [x] **Step 2：实现开源白名单导出校验脚本与 `.github/workflows/open-core-mirror.yml`**
  - 严格按 [契约 04 §1.1](./contracts/04-engineering-and-release-contract.md) 完整导出根文件与白名单目录：根 `Cargo.toml`、`Cargo.lock`、`rust-toolchain.toml`、`deny.toml`、`README.md`、`AGENTS.md`、`GEMINI.md`、`LICENSE-MIT`、`LICENSE-APACHE`、`NOTICE`，以及 `crates/raben-*`、`assets/themes/`、只读 `assets/branding/`、`scripts/`、`docs/`（缺任一根文档或锁文件都会导致导出树 `cargo check --locked` 或 `docs/README.md` 相对链接失败）；
  - 在临时导出树断言：① 零 `apps/desktop` 残留；② `cargo check --locked` 100% 通过；③ `cargo package --list -p raben-core` 不含 `assets/branding/**`，且 `cargo package -p raben-core --locked` 独立 `.crate` 打包编译通过（无跨 crate 根目录引用逃逸）；④ 三道文档门禁全绿。
- [x] **Step 3：执行全量 Rust + WASM 双特性 + 供应链 + 文档门禁**
  - Run:
    ```bash
    cargo fmt --check
    cargo clippy --workspace --all-targets -- -D warnings
    cargo test --workspace
    cargo build -p raben-core --target wasm32-unknown-unknown --no-default-features --features doc_md,formula
    cargo deny check
    cargo audit
    bash scripts/verify_open_core_export.sh
    python3 -B scripts/build_tokens.py --check && python3 -B scripts/check_contrast.py && python3 -B scripts/check_doc_links.py
    ```
  - Expected: 全部退出码 `0`（与 [`AGENTS.md`](../AGENTS.md) §4.3 门禁完全一致）。
- [x] **Step 4：完成 ≥ 3 个主流 MCP 宿主（Claude Code / Codex CLI / Antigravity CLI）端到端验收，正式清单 [`server.json`](../server.json) 就绪，发布准备见 [`release-readiness.md`](./release-readiness.md)**

---

## 6. Phase 1.5 与 Phase 2.0 衔接接口锚点（Option A）

Phase 1 交付后，后续阶段直接在本方案已落地骨架上平滑升级，无需破坏性重构：

| 后续阶段 | 周期 | 承接模块与核心增量（基于 Option A） | 复用自 Phase 1 的稳定接口 |
|---|---|---|---|
| **Phase 1.5 · 交付管线（核心代码与收口项已完成）** | 6 周 | ① 21 函数公式引擎 + Polars 下推 + `row_key` 锚定 + `formula-deps.json` 跨表级联 + `TODAY()/NOW()` 冻结；② `.xlsx ↔ .csv` 双向公式往返、外链/DDE 隔离与 `write_string` 防注入；③ `raben-view` SVG + LF `data-raben-cite` 血缘 + `$param` + `--reproducible` + 内嵌 Typst PDF（含 `embedded_tibetan_font` 内嵌 OFL-1.1 `Jomolhari-Regular.ttf`）+ 预净化断网 Chromium Deck PDF + Deck `slides` 离线放映运行时 + 页眉页脚/单 Logo 原语 + `raben check --strict`；④ `crates/raben-ipc/` 桥接（发布与三平台 CI 矩阵见 [`release-readiness.md`](./release-readiness.md)） | `Workspace`、`schema.rs`、`AnalysisEngine`、`ChangeSetManager`、`ToolRegistry`、`raben-core` `wasm32` (`doc_md,formula`) |
| **Phase 2.0 · 桌面审阅器（商业首版）** | 12 周 | 独立 Cargo `[workspace]` `apps/desktop/src-tauri/` + `apps/desktop/src/`（`React 19` + `Tailwind v4` + `CodeMirror 6` + Canvas `64×32` 虚拟网格 + ARIA `grid` 镜像）、Start Center 三平台持久路径一键 MCP 注册、ChangeSet 可视化与大表结构化 Diff UI、统一打印预览、8 套官方主题、**Pro Brand Kit**、Ed25519 离线 Soft Gate（含 `RABEN_BUILD_RELEASED_AT`）、藏文内容编辑与 `en / zh-CN / es` 首批界面 | 路径依赖 `../../crates/raben-core` 与 `raben-ipc`；通过 `ThemeProvider` / `BrandProvider` / `DeliveryHook` Trait 注入 Pro 能力，零修改开源内核 |
