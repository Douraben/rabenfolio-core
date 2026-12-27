# 契约 04：工程化、测试、供应链与发布

> 所属规范：[RabenFolio 架构设计规格书 v1.0](../architecture.md) · 决策记录：[ADR 索引](../adr.md)
> 文档状态：**v1.0 · Accepted** · 修订日期：2026-12-25 · 适用阶段：Phase 0 起全程

---

## 1. 工具链与版本策略

| 项目 | 约定 |
|---|---|
| **Rust 工具链** | `rust-toolchain.toml` 固定 stable 版本；**MSRV** = 固定版本减 2 个小版本，CI 单独作业校验；升级 MSRV 视为 minor 变更并写入 CHANGELOG |
| **Release 编译配置与内存分配器** | `lto = "fat"`、`codegen-units = 1`、`strip = "symbols"`（`raben-cli` 额外设 `panic = "abort"`），以控制 Polars + Typst 二进制体积（契约 03 §2.2）；Linux `musl` 静态目标（`cfg(target_env = "musl")`）**显式启用 `mimalloc`（或 `tikv-jemallocator`）**替代系统默认 `musl malloc`，避免 Polars / Rayon 多线程分配锁争用导致 3–10× 性能回退 |
| **Tauri** | 锁定 `2.x` 小版本，升级需通过桌面端 E2E 冒烟测试 |
| **Node** | `.nvmrc` 固定 LTS；包管理器 `pnpm`，提交 `pnpm-lock.yaml` |
| **Lockfile（双 Workspace 隔离）** | 根 `Cargo.toml` & `Cargo.lock` **仅包含纯开源 `crates/*`**（各开源 crate 显式设置 `exclude = ["../../assets/branding/**"]` 以禁止商标资产随 `crates.io` 分发）；`apps/desktop/src-tauri/` 设为**独立 Cargo `[workspace]`** 并维护自己的 `Cargo.lock`（通过路径依赖引用 `../../crates/raben-core`），保证构建可复现且公开镜像零闭源依赖泄露 |
| **版本号** | 开源 crates 与 `raben` CLI 遵循 SemVer；MCP 工具契约另设 `mcp_contract_version`，破坏性变更必须提升主版本并保留旧工具名至少一个大版本 |
| **提交规范** | Conventional Commits；`release-please` 自动生成 CHANGELOG 与版本号 |

### 1.1 Open-Core 单主干双 Cargo Workspace、许可证边界与自动镜像策略（方案 1 品牌只读镜像）
- **单主干双 Workspace（SSOT）**：私有 Monorepo（`Douraben/RabenFolio`）作为唯一日常开发主干，但从第一天起将**根 `Cargo.toml` 严格限定为纯开源 `crates/*`**，闭源桌面端 `apps/desktop/src-tauri/` 使用独立 Cargo Workspace 并以相对路径引用内核。这样双人团队仍可在单次 PR 中原子联调内核与桌面端，同时根 `Cargo.toml` 与根 `Cargo.lock` 100% 纯净无闭源成员；
- **许可证与商标保留（方案 1）**：仓库根目录提交 [`LICENSE-MIT`](../../LICENSE-MIT)、[`LICENSE-APACHE`](../../LICENSE-APACHE) 与 [`NOTICE`](../../NOTICE)（个人版权主体 `Raben (Douraben)`）——明确 `crates/*`、`assets/themes/*`、`scripts/*` 与开源规范采用 `MIT OR Apache-2.0` 双许可；`apps/desktop/*` 为商业专有代码；`RabenFolio` 名称与 `assets/branding/*` 曜石折纸渡鸦标识保留 100% 商标与品牌著作权（**不**适用 `MIT OR Apache-2.0` 许可，仅限官方仓库只读文档展示，严禁第三方商业套壳重分发，且通过 `Cargo.toml` `exclude` 从 `crates.io` 源码包中物理剔除）；
- **单向自动镜像（CI Mirror · 含 `assets/branding/` 只读白名单）**：Phase 1 开源发布起，通过 GitHub Actions（`git-filter-repo` / Copybara）在每次合并至 `main` 及打 Release tag 时，自动将开源白名单路径（根 `Cargo.toml` / `Cargo.lock`、`crates/raben-*`、`assets/themes/`、只读品牌展示目录 `assets/branding/`、`scripts/`、开源契约 `docs/` 与 `README.md` / `AGENTS.md` / `GEMINI.md` / `LICENSE-MIT` / `LICENSE-APACHE` / `NOTICE`）单向镜像同步至公开开源仓库——保证公开仓 `README.md` 顶栏徽标与全部架构文档链接完整渲染且 `check_doc_links.py` 100% 绿灯，同时在 CI 中用 **`cargo check --locked`** 断言导出树零闭源 `apps/desktop/` 残留且可独立零改写编译；公开仓库收到的外部社区 PR 经补丁审核合入主干后自动回推。

## 2. CI/CD 矩阵

| 作业 | 平台 | 触发 |
|---|---|---|
| `fmt` / `clippy -D warnings` / `cargo test` | Linux x64 | 每个 PR |
| 跨平台单元 + 集成测试 | macOS arm64、Windows x64、Linux x64 | 每个 PR |
| MSRV 构建与开源子树 `cargo check --locked` 独立编译校验 | Linux x64 | 每个 PR |
| `wasm32` 构建（`doc_md`、`formula`） | Linux x64 | 每个 PR（Phase 1 末启用，ADR-0001） |
| 设计 Token 与文档/SVG 门禁：`build_tokens.py --check` + `check_contrast.py`（每套主题 **64 项**共 512 项 WCAG AA / 胶囊 / 涨跌语义色 / 纸面 / 暗色打印映射 / 图表色 ΔE + 原型非文本色/动态插值/最小字号/ARIA 静态门禁）+ `check_doc_links.py`（Markdown & HTML 相对链接 + `#anchor` 锚点 + SVG `<defs>` ID 唯一性） | Linux x64 | 改动 `README.md`、`AGENTS.md`、`GEMINI.md`、`NOTICE`、`LICENSE*`、`assets/**`、`scripts/**` 或 `docs/**` 的 PR |
| i18n 词典 Key 完整性 | Linux x64 | 改动 `locales/**` 的 PR |
| 模糊测试（短时） | Linux x64 | 每晚 |
| 发布构建（CLI） | macOS universal、Windows x64 / arm64、Linux musl x64 / arm64（`mimalloc`） | 打 tag |
| 发布构建（桌面端） | macOS universal、Windows x64 / arm64、Linux x64（Linux arm64 桌面包留待 Phase 2.1+ 按需启用） | 打 tag |

**发布产物**：
- CLI：GitHub Releases 静态二进制（Linux 使用 musl x64/arm64 + `mimalloc`）、crates.io、Homebrew tap、MCP Registry 清单；
- 桌面端：`.dmg`（签名 + 公证，内嵌 `raben` 独立 Hardened Runtime 签名）、`.msi` / NSIS（Authenticode）、Linux x64 `.AppImage` / `.deb` / **Flatpak**（随包内置 `raben` CLI 与 Start Center 持久路径一键 MCP 注册；编译期嵌入 `RABEN_BUILD_RELEASED_AT`；Flathub 构建显式关闭内置 Tauri `updater` feature）；
- 每个产物附 SHA-256 校验和、**SBOM（CycloneDX）**与 **Sigstore / SLSA 构建来源证明（provenance）**。

## 3. 测试策略

| 层级 | 工具 / 方法 | 覆盖对象 |
|---|---|---|
| 单元测试 | `cargo test`、`vitest` | 解析器、公式函数、Sidecar 迁移、前端 store |
| **属性测试** | `proptest` | Staged Overlay 重放一致性、`SheetEditOverlay` 撤销/重做可逆性、ChangeSet 提交日志崩溃恢复（随机崩溃点注入，ADR-0006）、公式“标量 vs 下推”差分（ADR-0005） |
| **兼容语料** | 自建 + 参考 IronCalc / formulajs 用例 | Excel 公式（≥ 500 例）、多编码 CSV（11 语言样本）、多 Sheet `.xlsx` 往返 |
| **Golden 文件** | `insta` 快照 | `md_get_outline` JSON、HTML 编译产物、Typst 源码、MCP 错误信封 |
| **PDF 视觉回归** | PDF → PNG 后做像素差异比对（阈值 0.5%） | Typst Doc/Sheet、Deck 打印 |
| **MCP 与 CLI Schema 契约测试** | 黑盒 JSON-RPC 客户端 + CLI 快照 | 16 个工具的 `inputSchema` / `outputSchema`、截断上限、27 错误码 + 7 警告码、`readonly` 模式不注册写工具、`raben --schema` 与 MCP `ToolRegistry` 同源一致性 |
| **安全测试** | 专用用例集 | SQL 表函数逃逸、`../` / 符号链接逃逸 / 受保护控制路径写入拦截（`.git/**`、`.raben/**`、`.mcp.json`）、未信任外部 `[mounts]` 拦截、HTTP Origin/Host 伪造、IPC 令牌文件权限、零宽字符高亮（ADR-0010） |
| **模糊测试** | `cargo-fuzz` | CSV 嗅探器、A1 公式解析器、HTML Patch 选择器、Markdown 章节定位 |
| **桌面 E2E** | WebDriver（`tauri-driver`）+ Playwright 组件测试 | Start Center → 打开工作区 → 审阅 ChangeSet → Accept → 回滚 |
| **无障碍** | `axe-core` 自动检查 + VoiceOver / NVDA 手工清单 | [设计系统规范 §4](../design-system.md#accessibility-invariants) |
| **性能基准** | `criterion` + CI 趋势记录（回退超过 10% 即告警） | 1M 行 profile、视口 tile、公式重算、20 页 PDF |

## 4. 数据格式与 Schema 演进

1. 所有持久化格式（`workspace.toml`、Sidecar `*.meta.json` / `*.comments.json` / `*.deck.json` / `*.workbook.json`、ChangeSet JSON、`manifest.jsonl`、License）都带整数 `version`；
2. **向前迁移**：读取旧版本时在内存中迁移，**只在用户下次写入时**落盘为新版本，并先生成快照；
3. **前向兼容**：遇到未知字段**原样保留**并写回（serde 使用 `#[serde(flatten)] extra: Map`）；遇到高于自身的 `version` 时只读打开并提示升级，绝不降级覆盖；
4. 每个迁移函数都必须有 golden 测试：`fixtures/schema/<kind>/v<N>.json → v<N+1>.json`；
5. 弃用字段（如旧版 `derived_columns.expr_sql` 或批注 `anchor.quote`）至少保留一个大版本的读取兼容。

## 5. 签名密钥与发布安全

| 密钥 | 存放 | 轮换 |
|---|---|---|
| License 签发 Ed25519 私钥 | 云 KMS / HSM（不可导出），签发服务通过 KMS API 签名 | 每年一次；客户端内置**当前 + 下一把**公钥，License 携带 `key_id` |
| Tauri 自动更新 Ed25519 私钥 | CI 机密 + 离线备份（双人保管） | 发生泄露时紧急轮换：新版客户端内置新公钥，旧公钥签发一次过渡更新 |
| Apple Developer ID / Windows Authenticode 证书 | CI 机密（Windows 推荐云 HSM，如 Azure Trusted Signing） | 跟随证书有效期 |
| crates.io / Homebrew 发布令牌 | CI 机密，最小权限；crates.io 优先使用 Trusted Publishing（OIDC） | 每 90 天 |

- 发布流水线需两人审批（GitHub Environments protection rules）；
- 打 tag 的提交必须已签名（SSH / GPG / Sigstore gitsign）。

## 6. 供应链安全

- `cargo-deny`：许可证白名单（MIT / Apache-2.0 / BSD / ISC / Zlib / Unicode / OFL 字体）、禁止重复主版本、禁止 git 依赖；
- `cargo-audit` + `pnpm audit`：每个 PR 与每晚运行，高危漏洞阻断合并；
- `cargo-vet`（Phase 2 起）：对新增第三方 crate 做审计记录；
- Dependabot / Renovate 每周批量升级；
- **GitHub Actions 一律按完整 commit SHA 固定**（行尾注释标注对应版本 tag），由 Dependabot `github-actions` 生态每周升级（见 `.github/dependabot.yml`）；工作流默认 `permissions: contents: read`；
- 前端运行时零 CDN：所有运行时资源打包进应用或随包分发（设计原型的 Tailwind 也已改为本地文件，见 `docs/vendor/`）。

## 7. 诊断与支持（零遥测前提下）

- **默认不上报任何数据**；
- **用户主动导出诊断包**：`raben doctor --bundle` / 桌面端“帮助 → 导出诊断包”，生成本地 zip（版本、平台、WebView 版本、配置、最近日志、崩溃 minidump），**导出前在界面中展示全部内容并允许逐项剔除**；日志默认脱敏（路径哈希化、不含文档内容）；
- 本地日志：滚动保留 7 天 / 50 MB，存于用户日志目录，不写入工作区；
- 可选崩溃上报（opt-in，默认关闭），开启时明确列出上报字段。

## 8. 发布流程（Release Checklist）

1. `release-please` 生成版本号与 CHANGELOG PR；
2. 合并后打 tag → 全矩阵构建 → 签名、公证 → 生成 SBOM 与来源证明；
3. 冒烟测试：三平台安装 → 打开示例工作区 → MCP 握手 → 导出 PDF；
4. 灰度：先发 `beta` 更新通道（Tauri updater 多通道），观察 72 小时后推送 `stable`；更新清单必须写入 `released_at`，客户端据此执行契约 03 §4.2.1 的授权期限规则；历史版本安装包同步归档到下载页；
5. 发布 crates.io、Homebrew、MCP Registry；更新官网与文档。
