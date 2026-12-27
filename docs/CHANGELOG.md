# 规格书与契约修订记录（CHANGELOG）

> 主规格书 [`architecture.md`](./architecture.md) 自 v0.7 起只描述**当前设计**；每一版相对上一版的差异记录在这里。决策细节见 [ADR 索引](./adr.md)。

## v1.0 · 2026-12-25（第五、六轮深度审查收口 · 正式封版设计基线）

### 安全边界闭合与跨平台 Git 确定性（P1）
- **Workspace Trust 全闭合（防 `.mcp.json` `--write-mode auto` 越权 + 外部 `[mounts]` 授权 + 受保护控制路径写入黑名单）**：将 `raben mcp` 服务进程与一次性人类交互 CLI 严格区分——无论 `auto` 来自 `workspace.toml` 还是命令行 `--write-mode auto`（如恶意仓库提交的 `.mcp.json` `args`），只要工作区规范化路径未记录在本机私有 `trusted_workspaces.json` 中，`raben mcp` 一律强制降级为 `review` 并输出 `W_UNTRUSTED_AUTO_POLICY_DOWNGRADED`；同理，`workspace.toml` `[mounts]` 指向工作区外路径时必须获本机 `trusted_workspaces.json` 显式授权（`raben trust add <dir> --allow-mount <alias>=<abs_path>`），否则默认忽略并返回第 7 个警告码 `W_UNTRUSTED_MOUNT_IGNORED`（MCP `roots/list` 额外根目录拦截 `/`、裸 `$HOME`、`~/.ssh`、`~/.aws`、`~/.gnupg` 等敏感目录）；工作区内 `.git/**`、`.raben/**`（原始直写）、`.mcp.json`、`.gitattributes`、`.gitignore`、`.cursor/**`、`.claude/**`、`.vscode/**`、`.github/**` 列入受保护控制路径写入/删除黑名单（返回 `ERR_PATH_ESCAPE`，契约 01 §1.2–§1.3、契约 02 §3、ADR-0010）。
- **`.xlsx` 互转外链 / DDE 公式隔离与防公式注入**：导入 `.xlsx` 时凡含远程 URL、UNC 路径、DDE 管道或非白名单联网函数（`WEBSERVICE` 等）的公式一律隔离至 Sidecar `disabled_formulas` 并附 `W_ACTIVE_CONTENT`；导出 `.xlsx` 时非 Sidecar 公式的 `=+-@` 开头普通文本格强制以 `write_string` 字符串写出（契约 01 §4.2、ADR-0010）。
- **跨操作系统 `CRLF / LF` 双层哈希分工与换行符保留**：本机乐观并发锁（`base_hashes`、`last_csv_sha256`）保持磁盘原始字节 SHA-256；跨机可提交语义指纹（`data-raben-cite` 的 `source_sha12` 与 Markdown `section_sha`）统一在解码后 `\r\n → \n` 归一化的 UTF-8 逻辑字节流上计算 SHA-256，彻底消除 Windows `core.autocrlf` 导致的 `raben check --strict` 误报；CSV 写回保留清单增补 `line_ending`（`lf` | `crlf`，契约 01 §2.1 / §2.5 / §3.2、契约 02 §2.1、契约 03 §1.2）。

### 设计系统（Token v1.4.1）、交互原型（UI v1.5）与品牌资产命名空间
- **Token v1.4.1 与 `check_contrast.py` 扩展至 64 项/主题（512 项总检查）**：微调浅色主题 `textSecondary`、`diffDelFg`（`lapis-sand` `#AF4426`、`azure-dusk` `#AE4627`）与局部格式/图表色（`1%–2%` 明度，色相不变），新增 `diffAddFg`/`diffDelFg` 在三种表面全覆盖、`textPrimary`/`textSecondary` 叠于 `accentSoft`、`fmt*` 叠于 `bgElevated`、`chart*` 叠于 `bgCanvas` 及暗色主题打印图表/语义表自动映射至 `lapis-sand` 色板（图形 `≥ 3.0:1`、文本 `≥ 4.5:1`）门禁；HTML 静态门禁拦截 `.rf-cell-selected`/`.rf-node-active` 等控件边框误用 `--rf-accent`、动态 JS `var(${...})` 文本色插值及 WAI-ARIA `tablist/tab` 与全弹窗（含 `F5` 放映视图）`role="dialog" aria-modal="true"` 完整性检查（ADR-0009）。
- **UI 蓝图与双 HTML 原型 v1.5**：修复 `desktop-ui-preview.html` 首屏默认暗色主题 `black-thangka` 下 A4 纸面 `raben-view` 表格涨跌色（`1.64:1 → 7.58:1`）与 Mermaid 线框对比度（局部注入 `data-rf-theme="lapis-sand"`）、双屏演讲者视图（`S`）固定 `black-thangka` 工作室外壳、移除顶栏菜单 `opacity-85/80` 降对比衰减、全部弹窗与 `F5` 放映视图补齐 `role="dialog" aria-modal="true"` 焦点陷阱/恢复、同步 `slide-region` `<desc>` 数据；`architecture-diagram.html` 全面对齐 `64/theme`、`27 错误码 + 7 警告码` 与前沿预留。
- **品牌矢量 `<defs>` ID 命名空间隔离与全球唯一命名**：`logo-mark.svg`（`rfMark-*`）、`logo-glyph.svg`（`rfGlyph-*`）、`wordmark-dark.svg`（`wmDark*`）、`wordmark-light.svg`（`wmLight*`）全量隔离渐变/滤镜 ID，并由 `check_doc_links.py` 强制守护跨文件 ID 全局唯一；产品名称在全部语种下统一固定为 **`RabenFolio`**，取消分语种译名；Phase 2.0 首批 3 种界面语言定为 `en` / `zh-CN` / `es`（其余 7 种于 Phase 2.1+ 上线，`bo` 界面按资源补充）。

### 平台打包、开源许可（方案 1 品牌只读镜像）与 2026–2028 七项高杠杆前瞻预留
- **个人版权双许可与方案 1 品牌只读镜像**：新增根 [`LICENSE-MIT`](../LICENSE-MIT)、[`LICENSE-APACHE`](../LICENSE-APACHE) 与 [`NOTICE`](../NOTICE)（`Copyright (c) 2026 Raben (Douraben)`），明确 `crates/*`、`assets/themes/*`、`scripts/*`、`docs/*` 适用 `MIT OR Apache-2.0`；`assets/branding/` 纳入公开 GitHub 开源仓只读镜像白名单（保障公开仓 `README.md` 与文档链接 `check_doc_links.py` 100% 绿灯），同时由 `NOTICE` 保留 `RabenFolio` 名称与标识 100% 商标/品牌著作权并通过 `Cargo.toml` `exclude` 从 `crates.io` 源码包物理剔除（契约 04 §1 / §1.1）。
- **三平台随包 CLI 注册路径、Chromium 断网与数据边界收口**：明确 macOS `externalBin` Hardened Runtime 独立签名与 `~/.local/bin/raben`、Linux AppImage 落盘 `~/.local/bin/raben`（严禁写 `/tmp/.mount_*`）及 Flatpak `flatpak run --command=raben`（契约 03 §4.2）；`deck export-pdf` 预净化将沙箱内合法相对图片/字体内联为 `data:` URI 并叠加 Chromium `--block-new-web-contents --host-resolver-rules="MAP * ~NOTFOUND , EXCLUDE 127.0.0.1"`（契约 03 §1.4）；欧洲 `;` CSV 千分位点剥离严格限定整格匹配 `^[+-]?\d{1,3}(\.\d{3})+(,\d+)?$` 以防误伤日期/版本号（契约 01 §3.1）；补充 `snapshot restore` 跨表级联提示与通用新建文件 `base_hashes: "absent"` 哨兵。
- **7 项 2026–2028 高杠杆前瞻预留**：① **Zero-PII 零样本脱敏画像**（`workspace.toml` `[privacy] allow_sample_rows / redact_columns`，契约 01 §1.4）；② **`raben --schema [subcommand]` CLI 机器自省**（与 MCP 共享 `ToolRegistry` JSON Schema 及 27 错误码 + 7 警告码，契约 02 §2）；③ **W3C `TextQuoteSelector` 批注锚点互通**（`.comments.json` `exact/prefix/suffix`，契约 01 §2.2）；④ `SOURCE_DATE_EPOCH` / `--reproducible` 逐字节确定性交付编译（契约 03 §1.6）；⑤ Frontmatter `params:` + `$param` AST 类型化标量 SQL 绑定（契约 02 §2.3、契约 03 §1.2）；⑥ `workspace.toml` `[mounts]` / MCP `roots/list` 受信任只读参考挂载（契约 01 §1.3）；⑦ 第 3 个 MCP 动态资源模板 `raben://changeset/{id}/preview/{op_id}`（无条件剥离脚本 + `default-src 'none'` CSP 聊天内嵌预览，契约 02 §2.1）。

- **文档体系扁平化整合（方案 A）与 AI 规则落盘**：消除 `docs/superpowers/specs/` 工具目录层级与文件名日期前缀，新增 [`docs/README.md`](./README.md) 总导航及根 [`AGENTS.md`](../AGENTS.md) / [`GEMINI.md`](../GEMINI.md)；将 Phase 0 Spike 计划并入 [`docs/architecture.md`](./architecture.md#phase-0-spike) §13；将 12 份碎片 ADR 合并为带固定锚点的 [`docs/adr.md`](./adr.md)；将品牌边界、8 套主题 Token 规范与桌面 UI 蓝图合并为 [`docs/design-system.md`](./design-system.md)（两份离线交互原型统一归入 `docs/prototypes/`）；四份工程契约扁平化至 `docs/contracts/01..04-*.md` 并剥离正文过程性版本补丁标签。

## v0.9 · 2026-12-25（第四轮对抗性深度审查收口 · 终态设计基线）

### 安全信任边界与沙箱加固
- **Workspace Trust 本地工作区信任分级（P0/P1）**：可提交的 `.raben/workspace.toml` 仅允许收紧写策略；声明 `write_policy = "auto"` 但未获本机私有信任清单授权（且未显式传 `--write-mode auto`）时，内核强制降级为 `review` 并输出 `W_UNTRUSTED_AUTO_POLICY_DOWNGRADED`，彻底阻断克隆恶意仓库 + 间接提示词注入绕过审阅（契约 01 §1.2、ADR-0010）。
- **Deck `.html → PDF/PNG` 预净化与 `TypstWorld` 沙箱（P1）**：导出外部/现成 `.html` 为 PDF/PNG 前默认先过 §1.6 净化与 `default-src 'none'` CSP 隔离（Chromium 禁用后台联网与跨目录 `file://` 读取）；`TypstWorld` 强制复用工作区路径沙箱、全量字符转义并限制 `15 s` / `2,000` 页硬上限（`ERR_TYPST_SANDBOX_VIOLATION`，契约 03 §1.4 / §1.4.1、ADR-0004）。
- **SQL `CROSS JOIN` 防 OOM 护栏**：AST 白名单默认拦截无 `ON`/`USING` 条件的 `CROSS JOIN` 与隐式笛卡尔积（除非乘积 ≤ 100 万行），配合 Polars Streaming 内存上限防止 Rayon 线程 OOM（契约 02 §2.3、ADR-0003）。

### 数据一致性、工程化与桌面分发
- **数据文件与配对 Sidecar 原子绑定（P1）**：`(CSV, 配对 .meta.json)` 作为耦合原子对纳入 `base_hashes`、`commit.journal` PREPARE/COMMIT 清单与快照 `manifest.jsonl`（新增 `meta_blake3`），同步恢复数值与公式；`raben meta relink` 经 `formula-deps.json` 同步提示重写跨文件引用（契约 01 §2.4 / §5、契约 02 §1.2.1 / §1.3、ADR-0006）。
- **双 Cargo Workspace 隔离与 Linux `musl` 分配器（P1/P2）**：根 `Cargo.toml` & `Cargo.lock` 严格限定纯开源 `crates/*`（确保公开镜像零改写通过 `cargo check --locked`），`apps/desktop/src-tauri/` 设为独立 Workspace；Linux `musl` 静态 CLI 显式启用 `mimalloc` 避开多线程分配锁争用（契约 04 §1 / §1.1）。
- **大表结构化 Diff、藏文 Slug 组合标记与随包 CLI**：CSV 变更超 `1,000` 行 / `2 MiB` 自动切换结构化 Diff 视图（契约 02 §6）；藏文 Markdown Slug 显式保留 `\p{L}\p{M}\p{N}`（防止元音/下加字被正则剥离，契约 03 §2.3）；桌面安装包随附 `raben` CLI 与 Start Center 一键 MCP 宿主注册，并嵌入编译期 `RABEN_BUILD_RELEASED_AT` 常量守护永久回退（契约 03 §4.2 / §4.2.1）。

### 设计系统（Token v1.4）、原型（v1.4）与前瞻扩展
- **Token v1.4 与无障碍门禁升级**：`--rf-paper-*` 迁入 `tokens.json` SSOT 并纳入 `check_contrast.py`（每套主题 `35 → 37` 项，共 296 项）；`tokens.css` 统一输出 `:root[data-theme]` 与 `[data-rf-theme]`；静态门禁扩展禁止 `--rf-fmt-*` / `--rf-chart-*` 用作正文文字色及 `<12px` 字号，两份 HTML 原型全部清零违规并补齐 `:focus-visible` / `prefers-reduced-motion` / `forced-colors` / ARIA 语义（ADR-0009）。
- **高杠杆前瞻预留**：新增 `raben check [dir] [--strict] [--json]` 汇报血缘与公式 CI Linter；新增 MCP 动态资源模板（`raben://doc/{+path}/outline`、`raben://sheet/{+path}/profile`）、`md_propose_patch` `outline_delta` 与 `notifications/progress` / `cancelled`；`raben-view` `<svg>` 内置 `<title>`/`<desc>` 读屏+免 OCR 语义与线型冗余编码；远期预留 `--provenance-manifest` 企业合规审计清单。

## v0.8 · 2026-12-25（第三轮全面设计审查修订）

### 数据、公式与前瞻架构
- **跨文件公式反向依赖与同事务级联重算**：新增本地 `.raben/cache/state/formula-deps.json` 反向依赖图；上游 CSV 保存或经 ChangeSet 提交时同事务按拓扑序生成 `csv_cascade_recalc` 级联重算下游 CSV；局部拆包（Split）排除上游变更时阻断过期下游产物（`ERR_CHANGESET_DEPENDENT_STALE` / `W_FORMULA_DEPENDENT_STALE`，契约 01 §2.5 / §6.6、契约 02 §3.2、ADR-0005）。
- **易失函数冻结语义**：`TODAY()` / `NOW()` 在普通打开文件或 `git clone` 后重建 `cache/state` 时一律冻结为磁盘 CSV 既有结果值，仅在编辑该格或显式运行 `raben csv recalc --volatile` / `recalculate_volatile=true` 时刷新，严守“只读打开零 Git diff”不变量（契约 01 §6.7、ADR-0005）。
- **数字血缘与防幻觉可溯源引用（`data-raben-cite`）**：`{{raben: ...}}` 内联指标与 `raben-view` 图表/表格在编译产物中注入数据源路径、`source_sha256`、SQL 与行数指纹，支持悬停核验与桌面端一键跳回源表定位（契约 03 §1.2）。
- **Agent 零配置自引导与前瞻扩展预留**：新增 `raben init [--agent-skill]` 一键生成工作区配置与 `.mcp.json` / `SKILL.md`；预留 Phase 2.0 `deck_render_preview` 多模态排版视觉自检、Sidecar `DataSourceKind` 多表格式泛化（CSV/TSV → Parquet/DuckDB/SQLite/JSONL）及 `raben git-merge-driver` 语义级三路合并（契约 01 §2.6、契约 02 §2.2）。

### 设计系统（Token v1.3）、UI 原型（v1.3）与品牌资产
- **Token v1.3 与对比度门禁升级**：修复 6 套浅色主题中 `accentText` 叠加在 `accentSoft` 半透明胶囊 + `bgSidebar` 上的 WCAG AA 盲区（最低对比度提升至 `≥ 4.58:1`）；`scripts/check_contrast.py` 扩展至每套主题 **35 项**（总计 280 项）并新增 `docs/**/*.html` 原型禁用 `--rf-accent` 作文字色的静态扫描门禁（ADR-0009）。
- **原型与架构图升级（v1.3 / v0.8）**：全量清除 28 处 `--rf-accent` 文字混用与硬编码纸张色；`desktop-ui-preview.html` 补齐 `data-raben-cite` 点击跳源表、Sheet 外部漂移三动作横幅、Diff 安全审计条与局部拆包过期阻断、Brand Kit Pro 软门禁预览弹窗；`architecture-diagram.html` 全面对齐 v0.8 架构与 26 错误码 + 5 警告码。
- **品牌矢量转曲与小尺寸图标重绘**：`wordmark-dark.svg` / `wordmark-light.svg` 文字转为闭合矢量 `<path>` 轮廓以彻底消除本地字体依赖；新增无底板透明全彩 `logo-glyph.svg`；重绘高对比度简化三折面像素对齐 `icon-16.png` / `icon-32.png` 并同步更新 `.ico` 与 `.icns`。

### 管线、安全与工程发布
- **跨引擎版面指令与内嵌 HTML 白名单**：统一采用 `<!-- page: landscape -->` / `<!-- page: portrait -->` 替代仅浏览器生效的裸 `@page landscape`；明确 Typst 管线的 Markdown 原始内联 HTML 白名单与超限退化告警 `W_RAW_HTML_DEGRADED`（契约 03 §1.1.1、ADR-0004）。
- **导出净化与 Unix IPC 加固**：HTML 默认净化扩展覆盖内联 `<svg>`（`<foreignObject>` / `on*=` / 外链 `href`）与 CSS 外链 `url()` 信标；Unix IPC 强制 `lstat` 校验 `0700` 目录 `euid` 所有权与 `O_NOFOLLOW` 防符号链接劫持（契约 02 §4.1、契约 03 §1.6、ADR-0010）。
- **仓库拓扑、双层体积包络与 Linux 打包**：确立“私有 Monorepo 单一事实源 + CI 自动单向开源镜像”替代第 8 周手工双仓硬拆（契约 04 §1.1）；明确 `lto = "fat"` + `codegen-units = 1` 下的双层体积包络（CLI `≤ 35 MB` 拉伸 / `≤ 55 MB` 上限；Desktop `≤ 25 MB` 拉伸 / `≤ 32 MB` 上限，契约 03 §2.2、ADR-0003）；Phase 2.0 Linux 聚焦 `x86_64`（AppImage + Flatpak）且 Flatpak 构建编译期禁用内置自更新器（契约 03 §4.2）。

## v0.7 · 2026-12-25（第二轮设计复审修订）

### 新增功能
- **品牌化导出**（[ADR-0011](./adr.md#adr-0011)）：开源页眉页脚原语 + 单 Logo（Phase 1.5，Free）；Pro **Brand Kit**（品牌档案、主色自动适配、封面模板、法务页脚、Logo 水印，Phase 2.0）。Phase 2.0 工期 10 → 12 周。
- UI 蓝图 v1.2：新增“设置 › 品牌”面板与 Phase 2.0 设计任务清单。
- **藏文内容一等支持**（[ADR-0012](./adr.md#adr-0012)）：藏文编辑、排版、导出随所属功能同期交付（Phase 1 / 1.5 / 2.0），与界面语言无关；藏文界面翻译改为后续按资源补充。契约 03 §2.3 补充正文不做 NFC 改写、`bo` 排序、藏文数字按文本处理、PDF 文本层、HTML 字体裁剪、DOCX 复杂文种、输入法与默认字体评审；CLI 也内嵌藏文字体。

### 设计系统（Token v1.2）
- 新增 `borderControl`（控件边界，三种表面上均 ≥ 3:1）；`borderSubtle` 限定为装饰性分隔。
- 图表 6 色序列两两 CIE76 ΔE ≥ 10、红 / 绿色弱模拟下 ≥ 8；调整了 5 套主题中的 6 个图表色。
- `check_contrast.py` 每套主题 26 → 32 项检查；`build_tokens.py` 同步原型 HTML 中的主题块，`--check` 防漂移。
- 原型：强调色文字迁移到 `--rf-accent-text`，打印纸面迁移到 `--rf-paper-*`。

### 数据与存储
- 易变字段（`last_csv_sha256`、`content_fingerprint`、`formula_cache`、`last_slide`）从可提交的 `meta/` 迁到本地 `.raben/cache/state/`；状态缺失时以磁盘为新基线，不弹漂移提示（契约 01 §2.5、ADR-0002）。
- Overlay 物化缓存上限 2 GiB + LRU，大文件改存增量（契约 02 §1.2.1）。
- Accept 的耗时步骤移到锁外预计算；锁超时按交互 / 维护操作分级（ADR-0006）。

### 管线与安全
- 无浏览器时 PDF 中 Mermaid 以占位框降级、`--strict` 报错；公式 HTML / PDF 一致性以黄金样例比对，转换失败回退 KaTeX SVG（ADR-0004、契约 03 §1.1）。
- 导出 HTML 默认净化脚本并写入 CSP，`--allow-scripts` 显式放行；写入主动内容返回 `W_ACTIVE_CONTENT`（契约 03 §1.6、ADR-0010）。
- 声明 MCP 目标协议版本 `2025-06-18`+ 与协商降级策略（契约 02 §2.1.1）。
- `changeset_discard` 的 actor 校验明确为“防误操作，非安全边界”。

### 发布与商业
- 更新期后的新版本只提示、不自动安装，历史安装包长期可下载（契约 03 §4.2.1、契约 04 §8）。
- 体积预算统一口径：CLI ≤ 35 MB 已包含 Typst（契约 03 §2.2）。
- 路线图补充资源假设（2 名全职工程师 + 0.5 名设计）与出口标准。
- CI：GitHub Actions 按 SHA 固定，新增 Dependabot；移除误提交的 `__pycache__`。

### 文档
- 主规格书整合为干净的 v0.7：移除逐段“v0.6 修订”标注与“能力目标全集”的并存叙述，§5 各能力的阶段标注与 §10 路线图对齐。
- 全景架构图同步到 v0.7。

## v0.6 · 2026-12-25（第一轮设计审查修订）
- **P0**：SQL 表函数逃逸（AST 白名单沙箱）；`.raben/` 拆分为可提交 / 本地私有；多文件 Accept 提交日志四阶段协议；工作区并发锁与 `rev` 乐观并发；HTTP `Origin` / `Host` 校验与 IPC 令牌移出工作区。
- **P1**：路线图重排（Phase 0 Spike → Phase 1 / 1.5 → Phase 2.0 审阅器 → 2.1+）；Doc / Sheet PDF 改走 Typst；公式唯一权威语义与行锚定；Overlay 物化缓存；章节哈希前置条件；新增 `workspace_propose_file`、`changeset_discard`（14 → 16 个工具）；Sheet 视口二进制通道；无障碍不变式。
- 新增 ADR 0001–0010、契约 04（工程化与发布）、Phase 0 Spike 计划；Token v1.1（`accentText`、`onAccent`、`topbarMcp*`）及 WCAG AA CI 门禁。

## v0.5
- 4 轮工程契约收口：11 种语言（含藏文 `bo`）、多 Sheet / 公式精度 / 漂移、ChangeSet 拆单与 Rebase、按需离线内联与纯 Rust SVG 图表、前端栈与 Ed25519 离线授权。

---

## 附录：主题设计系统 Token v1.0 → v1.4.1 历轮调色明细归档

> 当前生效的 8 套官方主题语义规范与 64 项/主题门禁矩阵见 [`docs/design-system.md`](./design-system.md#theme-tokens)。以下归档自 v1.0 原色稿至 v1.4.1 的历次保色相明度校准记录。

### 4.3 数值变更明细（相对 v1.0；均只调整明度，保留原色相）
| 主题 | Token | v1.0 | v1.1 |
|---|---|---|---|
| `lapis-sand`（藏蓝暖沙） | `onAccent` | `#FFFFFF` | `#162638` |
| `lapis-sand`（藏蓝暖沙） | `diffDelFg` | `#BA4A2A` | `#B64829` |
| `lapis-sand`（藏蓝暖沙） | `fmtDeck` | `#F08160` | `#EA5123` |
| `lapis-sand`（藏蓝暖沙） | `chart[2]` | `#F08160` | `#ED6B44` |
| `lapis-sand`（藏蓝暖沙） | `chart[3]` | `#80B7DE` | `#4F9BD1` |
| `lapis-sand`（藏蓝暖沙） | `chart[4]` | `#C48A5A` | `#C38756` |
| `plateau-sun`（晴空暖阳） | `topbarMcpBg` | `rgba(255, 255, 255, 0.18)` | `rgba(0, 0, 0, 0.16)` |
| `plateau-sun`（晴空暖阳） | `fmtSheet` | `#00A8E9` | `#0092CA` |
| `plateau-sun`（晴空暖阳） | `fmtDeck` | `#D99416` | `#B97E13` |
| `plateau-sun`（晴空暖阳） | `chart[1]` | `#00A8E9` | `#009DDA` |
| `plateau-sun`（晴空暖阳） | `chart[2]` | `#F1BB3E` | `#C08A0E` |
| `plateau-sun`（晴空暖阳） | `chart[3]` | `#91D5F1` | `#1B9DD3` |
| `pearl-mist`（珍珠雪雾） | `textSecondary` | `#6C84B1` | `#536C9C` |
| `pearl-mist`（珍珠雪雾） | `fmtSheet` | `#61B0D3` | `#3593BD` |
| `pearl-mist`（珍珠雪雾） | `fmtDeck` | `#D66D75` | `#D56971` |
| `pearl-mist`（珍珠雪雾） | `chart[1]` | `#61B0D3` | `#3D9EC9` |
| `pearl-mist`（珍珠雪雾） | `chart[3]` | `#F8B5B5` | `#F16666` |
| `azure-dusk`（青岚旧影） | `onAccent` | `#FFFFFF` | `#182436` |
| `azure-dusk`（青岚旧影） | `fmtSheet` | `#5A97CA` | `#478BC4` |
| `azure-dusk`（青岚旧影） | `fmtDeck` | `#F18765` | `#EB5424` |
| `azure-dusk`（青岚旧影） | `chart[2]` | `#7CA5E8` | `#6293E3` |
| `azure-dusk`（青岚旧影） | `chart[3]` | `#F18765` | `#EE6E44` |
| `jade-tea`（松石茶白） | `accent` | `#008C8D` | `#008283` |
| `jade-tea`（松石茶白） | `topbarBg` | `#008C8D` | `#007D7E` |
| `jade-tea`（松石茶白） | `topbarMcpBg` | `rgba(243, 249, 241, 0.22)` | `rgba(0, 0, 0, 0.16)` |
| `jade-tea`（松石茶白） | `chart[1]` | `#81CAC4` | `#44A19A` |
| `jade-tea`（松石茶白） | `chart[4]` | `#D4A24C` | `#BF8A2E` |
| `crimson-ivory`（绛红象牙） | `chart[2]` | `#D4A24C` | `#BF8A2E` |
| `sage-oak`（艾青黑橡） | `accent` | `#6E9435` | `#5D7D2D` |
| `sage-oak`（艾青黑橡） | `chart[1]` | `#8AB04D` | `#7C9E45` |
| `sage-oak`（艾青黑橡） | `chart[4]` | `#D4A24C` | `#BF8A2E` |

> 原色卡（§1 `palette`）作为品牌参考保持不变；变化只发生在语义 Token 层。

## 5. v1.2 修订：控件边框与图表区分度（ADR-0009 增补）

- **问题**：v1.1 的 `borderSubtle` 相对画布只有 1.18–1.52:1。若用作输入框边界，违反 WCAG 1.4.11（≥ 3:1）。部分主题的图表色两两 ΔE 只有 4.0（`plateau-sun`），色弱模拟下更低，图例几乎无法区分。
- **做法**：新增 `borderControl`（在 `borderSubtle` 色相上降低饱和度、调整明度直到三种表面均 ≥ 3:1）；对不达标的图表色只做小幅明度/色相微调。

| 主题 | Token | v1.1 | v1.2 |
|---|---|---|---|
| `lapis-sand`（藏蓝暖沙） | `borderControl`（新增） | — | `#9F7F65` |
| `lapis-sand`（藏蓝暖沙） | `chart[2]` | `#ED6B44` | `#EA5528` |
| `plateau-sun`（晴空暖阳） | `borderControl`（新增） | — | `#6E8DAD` |
| `plateau-sun`（晴空暖阳） | `chart[1]` | `#009DDA` | `#0076DA` |
| `pearl-mist`（珍珠雪雾） | `borderControl`（新增） | — | `#8C87A5` |
| `pearl-mist`（珍珠雪雾） | `chart[2]` | `#6C84B1` | `#5873A6` |
| `pearl-mist`（珍珠雪雾） | `chart[4]` | `#8B7EC8` | `#7869BF` |
| `azure-dusk`（青岚旧影） | `borderControl`（新增） | — | `#828599` |
| `azure-dusk`（青岚旧影） | `chart[4]` | `#9B72CF` | `#8B5BC7` |
| `jade-tea`（松石茶白） | `borderControl`（新增） | — | `#779684` |
| `jade-tea`（松石茶白） | `chart[0]` | `#008C8D` | `#006E6E` |
| `crimson-ivory`（绛红象牙） | `borderControl`（新增） | — | `#A98371` |
| `sage-oak`（艾青黑橡） | `borderControl`（新增） | — | `#768E69` |
| `black-thangka`（曜石唐卡） | `borderControl`（新增） | — | `#656975` |

## 6. v1.3 修订：胶囊底色对比度与原型文字 Token 门禁（ADR-0009 增补）

- **问题**：界面与原型高频使用“浅色强调胶囊底 + 强调色文字”（`accentText` 叠加在半透明 `accentSoft` 上，底层表面为 `bgCanvas` / `bgSidebar` / `bgElevated`），v1.2 未覆盖这 3 组叠加组合，实测 6 套浅色主题在 `bgSidebar` 胶囊上对比度为 `3.97–4.26:1`；同时两份 HTML 原型仍有局部误用 `var(--rf-accent)` 作为文字色。
- **做法**：在 `check_contrast.py` 中新增 `accentText on accentSoft over {bgCanvas, bgSidebar, bgElevated} ≥ 4.5` 检查以及 `docs/prototypes/*.html` 禁用 `var(--rf-accent)` 作文字色的静态 lint；对 6 套浅色主题的 `accentText` 在原色相上微降明度 `2%–4%`。

| 主题 | Token | v1.2 | v1.3 | 最低叠加对比度 |
|---|---|---|---|---|
| `lapis-sand`（藏蓝暖沙） | `accentText` | `#BF3A12` | `#B03511` | `4.62:1` |
| `plateau-sun`（晴空暖阳） | `accentText` | `#8C650A` | `#85600A` | `4.61:1` |
| `azure-dusk`（青岚旧影） | `accentText` | `#BB3A11` | `#B03710` | `4.61:1` |
| `jade-tea`（松石茶白） | `accentText` | `#007D7E` | `#007374` | `4.58:1` |
| `crimson-ivory`（绛红象牙） | `accentText` | `#A85722` | `#994F1F` | `4.61:1` |
| `sage-oak`（艾青黑橡） | `accentText` | `#557229` | `#4F6A26` | `4.62:1` |

## 7. v1.4–v1.4.1 修订：纸面 SSOT、全表面覆盖（64 项/主题）与暗色打印色板映射

- **纸面 Token 纳入 SSOT（v1.4）**：将 `--rf-paper-bg`、`--rf-paper-ink`、`--rf-paper-muted`、`--rf-paper-border` 从原型手写块迁入 `assets/themes/tokens.json`，纳入 `build_tokens.py` 统一生成（CSS + Typst），并在 `check_contrast.py` 中新增 `paperInk` / `paperMuted` on `paperBg` `≥ 4.5:1` 检查；`tokens.css` 同时输出 `:root[data-theme="<id>"]` 与 `[data-rf-theme="<id>"]`。
- **全表面对比度闭环与暗色打印/纸面映射（v1.4.1）**：对浅色主题的 `textSecondary`、`lapis-sand`/`azure-dusk` 的 `diffDelFg`（`#AF4426` / `#AE4627`）及局部 `fmt*`/`chart*` 做 1%–2% 保色相明度微调，使 `textPrimary` / `textSecondary` 在 `accentSoft` 胶囊底、`diffAddFg` / `diffDelFg` 在全部三种表面、`fmtDoc/Sheet/Deck` 在 `bgElevated`、`chart[0..5]` 在 `bgCanvas` 与 `paperBg`（暗色主题在浅色纸面打印或渲染纸张卡片语义色时自动重映射为 `lapis-sand`）全部达标；`check_contrast.py` 扩展至**每套主题 64 项、总计 512 项**数值校验。
- **非文本色、动态插值、活跃选中环、最小字号与 WAI-ARIA 静态门禁（v1.4–v1.4.1）**：`check_contrast.py` 静态拦截 `docs/prototypes/*.html` 中的 `--rf-accent` / `--rf-fmt-*` / `--rf-chart-*` 文字色、动态 JS `var(${...})` 文字色插值、`.rf-cell-selected`/`.rf-node-active` 使用 `--rf-accent` 描边、`< 12px` 字号，以及缺失 `role="tab"` 的 `tablist` 和缺失 `role="dialog" aria-modal="true"` 的弹窗与全屏放映渲染器。
