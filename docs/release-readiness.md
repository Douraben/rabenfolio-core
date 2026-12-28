# RabenFolio Phase 1 / 1.5 发布就绪清单（Release Readiness）

> 所属规范：[RabenFolio 文档导航](./README.md) · [实施计划](./implementation-plan.md) · [契约 04：工程化与发布](./contracts/04-engineering-and-release-contract.md)  
> 更新日期：2026-12-26 · 当前版本：`0.1.0`

---

## 1. Phase 1 / 1.5 交付闭环状态

| 交付模块 | 状态 | 证据 / 入口 |
|---|---|---|
| 纯开源双 Workspace 隔离（`raben-core` / `raben-cli` / `raben-mcp` / `raben-ipc`） | **完成** | 根 [`Cargo.toml`](../Cargo.toml) 仅含 `crates/*`，排除 `spikes/*`、`apps/*` 与 `assets/branding/**` |
| `wasm32-unknown-unknown` 双特性构建（`doc_md,formula`） | **完成** | `cargo build -p raben-core --target wasm32-unknown-unknown --no-default-features --features doc_md,formula` 通过 |
| 21 函数公式引擎、跨表 `formula-deps.json` DAG 级联与 `TODAY()/NOW()` 冻结 | **完成** | [`crates/raben-core/tests/formula_phase15.rs`](../crates/raben-core/tests/formula_phase15.rs) |
| `.xlsx ↔ .csv` 双向公式互转、外链/DDE 隔离与 `write_string` 防注入 | **完成** | [`crates/raben-core/tests/xlsx_roundtrip.rs`](../crates/raben-core/tests/xlsx_roundtrip.rs) |
| `raben-view` SVG 图表、`data-raben-cite` LF 血缘与 `raben check --strict` | **完成** | [`crates/raben-core/tests/pipeline_phase15.rs`](../crates/raben-core/tests/pipeline_phase15.rs) |
| 内嵌 Typst PDF 沙箱 + 随包 OFL-1.1 藏文字体（`Jomolhari-Regular.ttf`） | **完成** | `embedded_tibetan_font` 特性默认随 `full` 启用，[`OFL-1.1.txt`](../crates/raben-core/assets/fonts/OFL-1.1.txt) 与 [`NOTICE`](../NOTICE) 已登记 |
| Deck `slides` 离线放映运行时（`nonce` + `B/W/G/L/S` + `@page` 讲义） | **完成** | `mode: slides` 或 `raben deck build --slides` 按需注入；普通 `doc` 零 `<script>` 且 `< 30 KB` |
| 页眉页脚原语（`page.header` / `page.footer`）与单 Logo 沙箱（`page.logo`） | **完成** | HTML（SVG 净化后 `data:` 内联）与 Typst PDF 双端共用 `PageChrome` 并经 `ws.resolve_read` 校验 |
| `raben-ipc` 私有 `0700` 运行时目录、`O_NOFOLLOW` 与首帧鉴权桥 | **完成** | [`crates/raben-ipc/tests/ipc_bridge.rs`](../crates/raben-ipc/tests/ipc_bridge.rs) |
| MCP 3/3 主流宿主端到端验证 | **完成** | [`crates/raben-mcp/tests/host_e2e_checklist.md`](../crates/raben-mcp/tests/host_e2e_checklist.md)（Claude Code / Codex CLI / Antigravity CLI） |

---

## 2. 三平台导出一致性验证（`scripts/verify_cross_platform_export.py`）

CI 中 [`.github/workflows/rust-ci.yml`](../.github/workflows/rust-ci.yml) 的 `cross-platform` 矩阵（`ubuntu-latest` / `macos-latest` / `windows-latest`）已接入 [`scripts/verify_cross_platform_export.py`](../scripts/verify_cross_platform_export.py)，使用固定 `SOURCE_DATE_EPOCH=1700000000` 验证：
- `report.md → out/report.html` 两次导出 SHA-256 逐字节一致，含 `data-raben-cite` 与 `default-src 'none'` CSP；
- `slides.md → out/slides.html` 含 `.rf-slide` 分页与匹配 `nonce` 的放映运行时脚本；
- `report.md → out/report.pdf` 两次导出 `%PDF-`、页数与字节长度一致；
- `raben check --strict --json` 退出码 `0` 且 `citations_checked >= 2`。

### 本地实测基线（macOS `Darwin arm64`，2026-12-26）

```json
{
  "platform": "Darwin",
  "arch": "arm64",
  "source_date_epoch": "1700000000",
  "report_html_sha256": "f6de46f5e02bd7198316eb87ac1ca5747a57c80347d380fff16939e8ce7beabc",
  "slides_html_sha256": "64bc2b37883313b9dacf9e516af63773e42729ed7382126e1f5a96072356b17a",
  "pdf_bytes": 26120,
  "pdf_pages": 1,
  "citations_checked": 2,
  "is_clean": true
}
```

| 平台 | 架构 | `report.html` SHA-256 | `pdf_pages` / `pdf_bytes` | 状态 |
|---|---|---|---|---|
| macOS (`Darwin`) | `arm64` | `f6de46f5e02b…7beabc` | `1` / `26,120 B` | **CI（`52067658538`）+ 本地已通过** |
| Linux (`ubuntu-latest`) | `x86_64` | `f6de46f5e02b…7beabc` | `1` / `26,120 B` | **CI（`52067658538`）通过，与 macOS 逐字节一致 + PDF 视觉回归 `<= 0.5%` PASS** |
| Windows (`windows-latest`) | `AMD64` | `92c4def05e5d…420c4d` | `1` / `26,120 B` | **CI（`52067658538`）通过，PDF 页数与字节数三平台完全一致** |

---

## 3. 开源镜像发布前检查单（Open-Core Mirror）

- **白名单校验脚本**：[`scripts/verify_open_core_export.sh`](../scripts/verify_open_core_export.sh)（验证零 `apps/desktop` 残留、`cargo check --workspace --locked`、全部 4 个 crate 零 `assets/branding` 泄露、`wasm32` 编译、`server.json` 校验与三道文档门禁）。
- **CI 工作流**：[`.github/workflows/open-core-mirror.yml`](../.github/workflows/open-core-mirror.yml) 在 `verify-export` 通过后，仅在 `Douraben/RabenFolio` 主仓通过 `sync-mirror` Job 单向推送白名单树至公开仓 `Douraben/rabenfolio-core`；[`.github/workflows/open-core-release.yml`](../.github/workflows/open-core-release.yml) 仅在 `Douraben/rabenfolio-core` 响应 `v*` 标签或手动触发，构建三平台 `raben` 二进制、CycloneDX 1.5 SBOM、Sigstore 溯源证明，并经 OIDC `crates-io` 环境按序发布 4 个开源 crate。
- **正式开启单向同步与开源发布的外部配置**：
  - [x] 创建目标公开开源仓库 `Douraben/rabenfolio-core`；
  - [x] 配置专用 Ed25519 Deploy Key（`OPEN_CORE_MIRROR_SSH_KEY` Secret，仅限 `Douraben/rabenfolio-core` 单仓写入）；
  - [x] 将根 `Cargo.toml`、`server.json` 指向 `Douraben/rabenfolio-core` 并就绪 `.github/workflows/open-core-release.yml`；
  - [x] 创建公开 `Douraben/homebrew-tap`（预置 `Formula/raben.rb`）并新增 [`scripts/render_homebrew_formula.py`](../scripts/render_homebrew_formula.py)（已回填 `v0.1.0` 真实 SHA-256，`5fb3005`）；
  - [x] 发布 `0.1.0` 至 `crates.io`（`raben-core` / `raben-ipc` / `raben-mcp` / `raben-cli` 全部 `HTTP 200`）并在 `Douraben/rabenfolio-core` 启用 `crates-io` OIDC 环境与 `ENABLE_CRATES_IO_OIDC=true`。

---

## 4. MCP Registry 上架检查单

- **正式清单**：仓库根 [`server.json`](../server.json)（`name: "io.github.Douraben/rabenfolio"`, `version: "0.1.0"`, 默认 `"--write-mode": "review"`, 支持 `2025-06-18` 与 `2025-03-26`）。
- **自动校验**：`python3 -B scripts/verify_mcp_registry.py --raben-bin target/debug/raben`（核对必填字段、`Cargo.toml` 版本一致、默认 `review` 策略及 `raben --schema` 16 工具 / 27 错误码 / 7 警告码）。
- **发布前人工项**：
  - [x] 完成 `crates.io` / GitHub Releases `v0.1.0` 资产发布与 `SHA256SUMS.txt` 校验和；
  - [x] 将 [`server.json`](../server.json) 升级为官方 `server.schema.json`（`2025-12-11`）格式并发布至 MCP Registry（`io.github.Douraben/rabenfolio@0.1.0` 已上线 `https://registry.modelcontextprotocol.io/v0/servers?search=rabenfolio`；`README.md` 已预置可见 `mcp-name: io.github.Douraben/rabenfolio`，供后续 `v0.1.1` 切换原生 `registryType: "cargo"`）；
  - [ ] 可选补充 Cursor 与 Gemini CLI 宿主（在配置认证密钥后）的 Layer 2 端到端记录。

---

## 5. Phase 0 Track B 待签收项（Phase 2.0 桌面发版前必过）

以下项目不阻塞 Phase 1 / 1.5 无头开源引擎发布，但须在 Phase 2.0 桌面端正式发版及将 `ADR-0004` / `ADR-0008` / `ADR-0012` 最终转为 `Accepted` 前完成：

- [ ] **ADR-0008**：三平台 Spike S2 基准已全部采集（macOS `WKWebView` `60.04 FPS` + **VoiceOver** + 藏文 IME 截图 [`macos-tibetan-ime-sheet.png`](../spikes/evidence/macos-tibetan-ime-sheet.png)；Windows 11 `WebView2` `144.06 FPS` / `p95 = 7.1 ms` + **NVDA `2026.3`**；Ubuntu 24.04 `irms` `WebKitGTK 4.1` `48.52 FPS` / `mean = 20.6 ms` / `p95 = 30 ms` / `Channel p95 = 3 ms`）；待补 Windows / Linux 藏文 IME 截图及 Phase 2 零拷贝 `rf_tile_v2` Linux `p95 ≤ 25 ms` 复测（见 [`spikes/s2-report.md`](../spikes/s2-report.md)）。
- [x] **ADR-0004**：Linux / Windows / macOS 三平台样例报告 PDF 页数与版式一致性已复核（`rust-ci` Run `52067658538` 全部 `1 page / 26,120 B`、Linux PDF 视觉回归 `<= 0.5%` PASS，macOS + Windows 11 `PC-DOULABEN` 交互式 CJK + 藏文 PDF 目视核验通过；见 [`spikes/s3-report.md`](../spikes/s3-report.md#6-三平台-ci-与真机-pdf-一致性复核adr-0004)）。
- [x] **ADR-0012**：已于 2026-12-27 经 `180 DPI` 样张对比确认选用 **候选 A：`Jomolhari-Regular.ttf`**（OFL-1.1，默认随包内置，`pdftotext` `ToUnicode` 提取逐字精确；见 [`spikes/s3-report.md`](../spikes/s3-report.md#4-藏文排版对比样张与-tounicode-实测adr-0012)）。
