# 契约 03：离线编译管线、11 语言国际化（含藏文 `bo`）、桌面栈与离线分发

> 所属规范：[RabenFolio 架构设计规格书 v1.0](../architecture.md)  
> 文档状态：**v1.0 · Accepted（标注 🧪 的条款为 Proposed，待 [Spike](../architecture.md#phase-0-spike) 验证）** · 修订日期：2026-12-25  
> 适用阶段：`Phase 1.5` 管线与 `Phase 2.x` 桌面端发布 · 相关决策：[ADR 索引](../adr.md)

---

## 1. 离线编译管线与无头 PDF 导出

### 1.1 按需离线内联策略（Accepted）
编译单文件 `.html` 前先扫描 Markdown/HTML AST，**严格按需打包离线依赖，零运行时外链 CDN**：
- **普通无图/无公式文档**：仅内联主题 CSS Tokens 与极简版心样式，单文件体积保持 **`< 30 KB`**；
- **含 Mermaid 代码块**：**默认在编译期预渲染为静态矢量 SVG**——桌面端由内置 WebView 离线渲染后序列化 SVG，CLI 优先使用探测到的无头浏览器渲染；产物中不再内联 Mermaid 运行时，单图通常仅数 KB，Typst PDF 管线直接嵌入同一 SVG。仅当 CLI 环境无可用渲染器时，才**回退**为内联本地随包的 `mermaid.min.js`（约 3 MB，编译时输出 `warn` 提示体积）；
  - **PDF 降级策略（[ADR-0004](../adr.md#adr-0004)）**：上述 JS 回退**只对 HTML 有效**——Typst 不能执行 JavaScript。CLI 无可用渲染器时导出含 Mermaid 的 PDF：默认在原位置排版“占位框 + 原始 Mermaid 源码（等宽）+ 提示文字”，并输出 `W_MERMAID_NOT_RENDERED`；传入 `--strict` 时返回非零退出码与 `ERR_MERMAID_RENDERER_UNAVAILABLE`。Spike S3 同时评估纯 Rust Mermaid 渲染器（流程图 / 时序图子集），覆盖率达标后作为 CLI 的首选渲染器，彻底消除这条降级路径；
- **含 LaTeX / KaTeX 公式**：按需内联离线 KaTeX CSS 与最小 WOFF2 字体子集；
  - **HTML 与 PDF 公式一致性（[ADR-0004](../adr.md#adr-0004)）**：HTML 由 KaTeX 渲染、PDF 由 Typst math 渲染，两套引擎的语法覆盖与字形并不相同。约定：公式源码一律以 LaTeX 为准；PDF 管线经 `LaTeX → Typst math` 转换器处理，**无法转换的公式自动改用 KaTeX 预渲染 SVG 嵌入 PDF**（而不是报错或丢失）；CI 维护 ≥ 200 条公式黄金样例，同时渲染 HTML 与 PDF 并做截图差异比对，差异超过阈值即视为转换器缺陷。
- **Deck `slides` 模式**：按需内联轻量放映运行时（键盘导航、`B`/`W`/`G`/`L`/`S` 双屏演讲者视图与 `@page` 讲义打印样式）。

#### 1.1.1 跨引擎横向插页指令与 Markdown 内嵌原始 HTML 白名单子集
- **统一局部横向插页语法**：使用标准 Markdown HTML 注释指令 `<!-- page: landscape -->` 与 `<!-- page: portrait -->` 包裹超宽表格或大型架构图——HTML 编译器将其映射为 `<section class="rf-page-landscape">`（绑定 CSS Named Page `@page landscape`），Typst PDF 编译器将其映射为 `#page(flipped: true)[...]`，实现一套纯净源码在双端行为一致。
- **Typst PDF 中的原始内联 HTML 白名单**：Markdown 正文中混入的原始 HTML 在 Typst PDF 管线中明确支持以下结构化安全子集：`<br>`、`<sub>`、`<sup>`、`<kbd>`、`<mark>`、`<u>`、`<details>/<summary>`、工作区内本地 `<img src="..." width="...">` 以及分页/方向注释指令（`<!-- pagebreak -->`、`<!-- page: ... -->`）。超出该子集的任意复杂 HTML DOM 块（如自定义 `<div style="...">`）在 HTML 产物中经 §1.6 净化后保留，在 Typst PDF 中自动降级为带边框的纯文本/提示块并返回警告 `W_RAW_HTML_DEGRADED`（`--strict` 下拒绝编译）。

### 1.2 `raben-view` 纯 Rust 响应式矢量 SVG 图表、参数化模板与数字血缘溯源
- `raben-view` 支持的 `table`、`chart:bar`、`chart:line`、`chart:pie`、`kpi` 由 `raben-core` **直接以纯 Rust 生成自适应 `<svg>`**；
- 图表色板直接引用 CSS 变量 `var(--rf-chart-1..6)`，天然跟随 8 套官方主题切换；多系列折线图自动叠加线型（实线/虚线/点划线）与点形冗余编码，兼顾色盲与黑白激光打印；
- **暗色主题打印 / `Ink-Saver` / Typst PDF 图表与语义色自动重映射**：当活动主题为暗色主题（如 `black-thangka`，其高明度图表色 `--rf-chart-1..6` 与语义涨跌色 `--rf-diff-add-fg` / `--rf-diff-del-fg` 专为深色背景调优，直接印在浅色纸面 `--rf-paper-bg` 上对比度会跌至 `1.64:1–2.87:1`）时，Doc `Page A4` 纸面视图、Deck `Ink-Saver` 省墨打印及 Typst PDF 矢量渲染器**自动将纸面内的数据图表与语义涨跌表格重映射至高对比浅色打印色板 `lapis-sand`**（HTML 局部注入 `data-rf-theme="lapis-sand"`，Typst 绑定 `lapis-sand` 纸面色板，确保图形 `>= 3.0:1`、文本 `>= 4.5:1`）；
- **Frontmatter `params:` 与 `$param` 参数化绑定**：支持在文档 Frontmatter 声明类型化默认参数（如 `params: { region: "APAC", fiscal_quarter: "2026-Q4" }`），并在 CLI（`--param key=val`）或 MCP `deck_build_and_export(params)` 编译时覆盖，通过契约 02 §2.3 的 AST 标量占位符 `$region` 安全注入 `raben-view` 查询，零 SQL 字符串拼接风险；
- **读屏无障碍 + 下游 AI 免 OCR 直读语义**：每个导出的 `<svg>` 默认包含 `role="img" aria-labelledby`，内嵌 `<title>` 与紧凑结构化数据摘要 `<desc>`（系列名、极值、汇总与样本点），同时满足 Section 508 / EAA 合规与外部 Agent 免截图直读精确图表数据；
- 内联约 `1 KB` 原生 Hover Tooltip 脚本；单图体积仅 `2–6 KB`，在实体打印与 PDF 导出中 100% 保持矢量锐利、绝不丢图；
- **可验证数字血缘（`data-raben-cite`）**：内联指标 `{{raben: ...}}` 与 `raben-view` 编译产出 HTML 时，自动在包裹节点写入 `data-raben-cite="<rel_source_path>#<cell_or_query_digest>@sha256:<source_sha12>"`——其中 `source_sha12` 统一采用契约 01 §2.5 的**按源编码解码 UTF-8 后 `\r\n → \n` 逻辑换行归一化 SHA-256 前 12 位**，消除 Windows 与 macOS/Linux 跨平台校验假阳性（Typst PDF 可选写入文档元数据/隐藏注释；企业合规场景远期预留 `--provenance-manifest` 伴随导出签名审计清单 JSON）。桌面工作台点击任意带 `data-raben-cite` 的数字或图表，一键跳转并高亮源数据表对应单元格或查询结果；接收方在浏览器悬停即可核验数据来源哈希，从根源消除高管审阅 AI 汇报时的“幻觉数字焦虑”。

### 1.3 SQL 超时与局部降级渲染
- 单个 `raben-view` 查询默认超时 **`5,000 ms`**，嵌入表格硬上限 **`500` 行**（超出附截断说明与总行数提示）；
- 默认（非 `--strict`）模式下，单块 SQL 语法错或超时仅在该位置渲染带错误码的局部诊断卡片，不阻断整份报告编译；传入 `--strict`（如 CI 流水线）则返回非零退出码。

### 1.4 PDF 引擎分工、预净化沙箱与无头 CLI 浏览器探测顺序（🧪 [ADR-0004](../adr.md#adr-0004)）
- **Doc（`.md`）与 Sheet（`.csv`）→ PDF / 打印**：由内嵌 **Typst**（纯 Rust）生成，桌面端与 CLI 一致，**无需系统浏览器**；页眉页脚 `{{page}} / {{total_pages}}`、镜像边距、分栏、横向插页、封面与目录均由 Typst 原生实现；
- **Deck（`.html`）→ PDF / PNG（预净化 + 本地资源 `data:` 内联 + 套接字封锁）**：固定尺寸一页一幅，桌面端用内置 WebView 打印，CLI 按下列顺序探测 Chromium 系浏览器。**无论桌面 WebView 还是 CLI Chromium，导出外部或现成 `.html` 为 PDF/PNG 前必须默认执行两步沙箱预处理并写入隔离临时文件**：
  1. **沙箱解析并内联工作区内相对资源**：先经工作区路径沙箱（`canonicalize` + 根目录前缀 + 拒绝越界符号链接）解析 HTML/CSS 引用的工作区内相对本地图片与字体，将其编码内联为 `data:` URI（任何 `../` 越界、`file:///etc/...` 绝对路径或 `http(s)://` 远程引用一律剥离并告警）；
  2. **§1.6 白名单净化与 `default-src 'none'` CSP 注入**：默认剥离全部脚本与主动内容（仅显式传入 `--allow-scripts` 时才放行文档内脚本，且即便开启 `--allow-scripts`，CLI Chromium 亦通过下方 `--host-resolver-rules` 从套接字解析层阻断一切外网连接）：

1. 显式参数 `--browser-path` 或环境变量 `RABEN_BROWSER_PATH`；
2. 平台默认路径探测：
   - macOS：Google Chrome → Chromium → Microsoft Edge → Brave Browser；
   - Windows：Chrome → Edge → Brave（查 `PATH` 与常见 `Program Files`）；
   - Linux：`google-chrome` → `chromium` → `chromium-browser` → `microsoft-edge`；
3. 调用参数：`--headless=new --disable-gpu --no-pdf-header-footer --block-new-web-contents --disable-background-networking --host-resolver-rules="MAP * ~NOTFOUND , EXCLUDE 127.0.0.1" --virtual-time-budget=5000 --print-to-pdf=<out>`；
4. 若全部未命中，返回稳定错误码 `ERR_PDF_BROWSER_NOT_FOUND` 与清晰安装提示；Linux 环境检测到缺失 CJK 或藏文字体时，额外输出字体包安装建议（如 `fonts-noto-cjk`、`fonts-noto-core`）。

#### 1.4.1 内嵌 `TypstWorld` 路径沙箱与资源护栏
- `raben-core` 实现的 `TypstWorld` 虚拟文件系统**强制复用工作区路径沙箱**（`canonicalize` + 根目录前缀 + 拒绝越界符号链接），仅放行工作区内显式引用的本地图片与随包字体，彻底阻断恶意文本构造 `#read("../../etc/passwd")` 窃取工作区外文件；
- Markdown / CSV 单元格内容转 Typst 时强制采用结构化 AST 节点或全量标记字符转义（`#`、`$`、`@`、`<`、`>`、`\` 等），防止单元格内容注入 Typst 脚本；
- 单次 Typst 排版强制执行资源护栏：默认超时 **`15 s`**、最大输出页数 **`2,000` 页**，越界或触发路径违规一律中止并返回稳定错误码 `ERR_TYPST_SANDBOX_VIOLATION`。

---

### 1.5 导出页眉页脚原语与 Brand Kit（[ADR-0011](../adr.md#adr-0011)）
- **页眉页脚原语（开源 `raben-core`，Free 与 CLI 均可用）**：Frontmatter `page.header` / `page.footer` 可写单个字符串（居中）或 `{ left, center, right }` 三段文本模板，变量与主规格书 §5.5 一致：`{{title}}` `{{author}}` `{{section}}` `{{date}}` `{{page}}` `{{total_pages}}`；可选 `page.logo` 指定 **1 个**工作区内的本地图片，显示在页眉左侧（经路径沙箱解析，SVG 会先净化）。HTML（`@page` 边距盒 + 屏幕版顶栏）、Typst PDF、DOCX（页眉页脚部件）三种导出语义一致。
- **Brand Kit（Pro，桌面端）**：通过 `trait BrandProvider` 注入，内核只负责“把一份已解析好的品牌参数应用到排版”，**不含任何授权判断**。桌面端 Pro 实现提供多套品牌档案、品牌主色适配、封面模板、法务页脚、Logo 斜纹水印，以及批量导出时选择档案。
- **品牌主色适配**：Brand Kit 的主色会替换主题的 `accent`，并调用与 `scripts/check_contrast.py` 相同的规则重新推导 `accentText`（须同时满足在三种表面及 `accentSoft` 胶囊底上 ≥ 4.5）与 `onAccent`；不达标时只调整明度，并在界面中展示调整后的实际色值。

### 1.6 导出产物净化、CSP 与确定性可复现构建
- **默认净化**：导出 / 分享单文件 HTML（以及 §1.4 中 Deck `.html → PDF/PNG` 渲染前预处理、契约 02 `raben://changeset/{id}/preview/{op_id}` 实时预览端点）时，对用户与 Agent 写入的 HTML 及**内联 `<svg>`** 做严格白名单净化——移除 `<script>`、`<iframe>`、`<object>`、`<embed>`、`<svg>` 内的 `<foreignObject>` 与外部 `<use href>` / `xlink:href`、全部 `on*=` 事件属性、`javascript:` / `data:text/html` URL，以及 `<link rel="stylesheet" href="http...">` 与内联样式中的外部 `url(http:/https://...)` 引用，确保编译期即剥离一切外链。RabenFolio 自身注入的运行时（放映运行时、图表 Tooltip）在净化之后才注入，并携带 CSP `nonce`。
- **CSP**：产物 `<head>` 写入 `<meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src data: blob:; style-src 'unsafe-inline'; font-src data:; script-src 'nonce-<NONCE>'">`，配合“零外链”不变式，产物在接收方浏览器中无法发起任何网络请求。
- **确定性可复现构建（`--reproducible` / `SOURCE_DATE_EPOCH` · v1.0）**：常规导出使用密码学安全随机 16 字节 Base64 作为 `<NONCE>`；当传入 `--reproducible`（或 MCP `deck_build_and_export(reproducible: true)`）或环境存在 `SOURCE_DATE_EPOCH` 时，自动切换为确定性构建——`<NONCE>` 由 **`BLAKE3_keyed("raben-csp-nonce", inputs_merkle_root)`** 前 16 字节 Base64 确定性派生，同时将 HTML 构建元数据与 Typst PDF 文档创建时间戳锚定至 `SOURCE_DATE_EPOCH`（未设置时取 `0` UTC），保障 CI 黄金快照与企业合规归档逐字节可复现验证。
- **显式放行**：`--allow-scripts`（CLI）/ 导出对话框中的“保留文档内脚本（不安全）”开关会跳过净化并改用宽松 CSP；产物中写入 `<meta name="raben-unsafe-scripts" content="true">` 便于审计（注：MCP 宿主内嵌预览资源 `raben://changeset/{id}/preview/{op_id}` 永不放行脚本）。
- PDF / PNG / DOCX 导出默认不执行任何文档内脚本（Deck `.html → PDF/PNG` 仅在显式 `--allow-scripts` 时例外，且仍受 §1.4 Chromium 网络解析封锁保护）。

## 2. 全球 11 种官方支持语言与藏文（`bo`）一等排版契约

> **界面语言 vs 内容文字（[ADR-0012](../adr.md#adr-0012)）**：本节区分两件事——**界面本地化**（菜单与提示语翻译，§2.4 分批上线）与**内容文字支持**（在任何界面语言下编辑、排版、导出该文字）。**藏文内容为一等能力，随所属功能同期交付（Phase 1 起）**；藏文界面翻译后续按资源补充，不设固定排期。

### 2.1 11 语言默认地区配置矩阵

| BCP-47 | 语言显示名 | 默认纸张 | 常见 CSV 分隔符 / 小数点 | 历史编码回退优先级 | UI 字体栈策略 |
|---|---|---|---|---|---|
| `en` | English | US `Letter`（其他英语区 `A4`） | `,` / `.` | `Windows-1252` | OS 原生无衬线 |
| `zh-CN` | 简体中文 | `A4` | `,` / `.` | `GB18030` → `GBK` | PingFang SC / Microsoft YaHei UI / Noto Sans CJK SC |
| `zh-TW` | 繁體中文 | `A4` | `,` / `.` | `Big5` → `GB18030` | PingFang TC / Microsoft JhengHei UI / Noto Sans CJK TC |
| `bo` | བོད་ཡིག（藏文） | `A4` | `,` / `.` | 仅标准 UTF-8 | **CLI 与安装包内嵌藏文字体（完整藏文区段）**；界面翻译后续补充 |
| `ja` | 日本語 | `A4`（预设含 `B5 JIS`） | `,` / `.` | `Shift-JIS` → `EUC-JP` | Hiragino Sans / Yu Gothic UI / Noto Sans CJK JP |
| `ko` | 한국어 | `A4` | `,` / `.` | `EUC-KR` | Apple SD Gothic Neo / Malgun Gothic / Noto Sans CJK KR |
| `es` | Español | `A4`（美西 `Letter`） | `;` / `,` | `Windows-1252` | OS 原生无衬线 |
| `fr` | Français | `A4` | `;` / `,` | `Windows-1252` | OS 原生无衬线 |
| `de` | Deutsch | `A4` | `;` / `,` | `Windows-1252` | OS 原生无衬线 |
| `pt` | Português | `A4` | `;` / `,` | `Windows-1252` | OS 原生无衬线 |
| `ru` | Русский | `A4` | `;` / `,` | `Windows-1251` → `KOI8-R` | OS 原生无衬线 |

### 2.2 字体内嵌与安装包体积预算包络（Accepted · 已由 Spike S1/S3 四合一合编验证）
- **内嵌字体**：桌面安装包与 `raben` CLI 均内嵌 OFL 授权的藏文字体（候选 **Noto Sans Tibetan**，约 `450 KB`；默认字体由 Spike S3 字体对比 + 母语评审确定，见 §2.3），以及拉丁等宽代码字体子集，确保 macOS / Windows / Linux 全平台藏文字形锐利、大小匀称、零方块。**藏文字体保留完整藏文区段与 GSUB/GPOS 排版表，不按文档内容裁剪**（用户可输入任意藏文）；
- **编译裁剪规范**：Release 构建强制启用 `lto = "fat"`、`codegen-units = 1`、`strip = "symbols"`（CLI 二进制额外启用 `panic = "abort"`），Polars 与 ICU4X 仅开启最小必需 feature；
- **理想目标分解（Stretch Target，压缩后）**：

| 组成 | 理想预算（压缩后） |
|---|---|
| Tauri 壳 + 前端 bundle | ≤ 6 MB |
| `raben-core`（含裁剪后 Polars） | ≤ 12 MB |
| Typst 排版引擎 | ≤ 5 MB |
| KaTeX 字体子集 + 藏文字体（完整藏文区段） + 等宽代码字体子集 | ≤ 2 MB |
| **合计** | **≤ 25 MB** |

> Mermaid 渲染在桌面端复用系统 WebView，无需随包分发 Chromium。

- **总体积双档包络（双档弹性包络，避免为苛求极限体积而阉割核心 SQL / Typst 能力）**：

| 产物 | 理想目标（Stretch） | 可接受上限（Ceiling） | 口径说明 |
|---|---|---|---|
| `raben` CLI 单二进制（strip + fat LTO，未压缩） | **≤ 35 MB** | **≤ 55 MB** | **已包含** Polars 裁剪版、Typst、ICU4X `bo` 排序数据与内嵌藏文字体；若 Spike S1/S3 落在 35–55 MB 区间则直接接受，超出 55 MB 再评估切换 DataFusion |
| 桌面安装包（压缩后） | **≤ 25 MB** | **≤ 32 MB** | 含 Tauri 壳、前端资源、内嵌内核与字体包 |
| 单文件 HTML（无图无公式） | < 30 KB | < 30 KB | 硬上限，见 §1.1 |

### 2.3 藏文（`bo`）内容编辑与排版硬护栏（[ADR-0012](../adr.md#adr-0012)）
- **触发条件与界面语言无关**：`:lang(bo)`、Frontmatter `lang: bo`，或检测到包含藏文 Unicode 区段（`U+0F00–U+0FFF`）的段落 / 表格单元格。即使界面是 `en` / `zh-CN` / `es`，以下规则同样生效：
  - **行高放大**：正文与编辑器设置 `line-height: 1.7`；禁止使用 `overflow-y: hidden` 固定截断高度；
  - **Sheet 虚拟网格自适应行高**：检测到行内含藏文字符时，行高按所用字体的实际 ascent / descent 计算，**最小 `32px`**（默认 `26px`），防止深叠加的下加字 / 元音符号被裁切；
  - **光学字号补偿**：相对拉丁基准字号放大约 `1.08×`，规避跨平台（尤其 Windows `Microsoft Himalaya`）视觉偏小问题；
  - **音节换行**：遵循藏文音节分隔符 tsheg（`་` `U+0F0B`）断点规则，禁止把一个叠加音节强行拆行；
  - **Unicode NFC 寻址与藏文组合标记保留**：Markdown `section_id` Slug、搜索索引与文件名映射统一做 **NFC** 正规化，完整保留非 ASCII 字符；正则过滤必须保留 **`\p{L}\p{M}\p{N}`**（显式保留藏文元音与下加字等 `Mn`/`Mc` 组合标记 `U+0F71–U+0FBC`，绝不套用仅保留 `\p{L}\p{N}` 的正则），音节分隔符 tsheg `་`（`U+0F0B`）保留或规范映射为连字符 `-`，避免藏文标题 Slug 退化失真。
  - **正文不改写**：NFC 只作用于索引侧，**绝不回写 `.md` / `.csv` 正文**（藏文元音组合在 NFC 下会被重排，改写可能影响显示与 SHA-256 冲突保护）；比较与搜索在索引侧完成。
- **编辑（Phase 2.0）**：CodeMirror 源码编辑与 Sheet 单元格编辑器正确处理系统藏文输入法（Windows 藏文键盘、macOS Tibetan-Wylie / Otani、Linux ibus-m17n）的组合输入；光标与删除以字素簇为单位，不把叠加音节拆散；查找替换按音节匹配。TipTap 可视编辑（Phase 2.1+）沿用同一约束。
- **排序**：Sheet 排序、筛选面板与 `raben-view` 分组支持 `collation = "bo"`（ICU4X / CLDR 规则，按基字排序）；`workspace.toml` 顶层 `collation` 字段可设默认值；SQL `ORDER BY` 默认按码点排序，并在文档中注明。
- **藏文数字**（`༠–༩`，`U+0F20–U+0F29`）：CSV 类型推断与公式默认按**文本**处理，不自动转为数值。
- **PDF**：Typst 输出的 PDF 必须带正确的 ToUnicode 映射，复制 / 搜索得到的文字与原文逐字符一致（CI 用文本提取比对）。
- **HTML 导出**：按需内联藏文字体时，若按文档字符裁剪，必须保留 GSUB/GPOS 闭包（叠加字形）；`<html lang>` 与段落 `lang="bo"` 正确标注。
- **DOCX（Phase 2.1+）**：藏文按 Word 复杂文种处理——设置 `w:rFonts w:cs`、`w:cs` 与 `w:lang w:bidi="bo-CN"`，字号同时写 `w:szCs`，避免方块或字号偏小。
- **默认字体评审**：Spike S3 对比 Noto Sans Tibetan 与乌金体衬线字体（如 Noto Serif Tibetan、Jomolhari），由 1–2 位母语用户评审确定正文默认字体；用户可在 `[brand]` / 主题中覆盖。

### 2.4 长文本语种与翻译工程约束
- **品牌名称全语种统一不变式**：项目与产品名称在全部 11 种界面语言、应用窗口标题、安装包元数据、菜单与导出署名中**统一固定为 `RabenFolio`**（引擎/CLI 为 `raben`），不分语种翻译或另设本地化产品名；
- **防溢出设计**：德语（`de`）与俄语（`ru`）UI 字符串通常比中/英文长 `30%–45%`；工具栏、Tab 与 Inspector 标签强制支持弹性换行、超长省略与 Hover Tooltip；
- **词典校验**：前端按已上线语种维护 `locales/<bcp47>.json`（Phase 2.0 首批 3 份，Phase 2.1+ 扩展至 10 份，`bo` 后续按资源补充）；缺失 Key 优雅回退至 `en`（`bo` 优先回退 `zh-CN` 再回退 `en`），CI 自动化脚本校验已启用语种的 Key 完整性；
- **协议层稳定**：MCP 工具名、参数名与错误码保持英文不变，桌面 UI 与 CLI 面向人类输出全面本地化。
- **RTL 预留**：前端样式一律使用 CSS 逻辑属性（`margin-inline-start`、`padding-inline`、`inset-inline-end`、`text-align: start` 等），禁止 `left`/`right` 物理方向写法（Lint 规则 `stylelint-use-logical`），为未来加入阿拉伯语、希伯来语等从右到左语言预留零成本扩展。
- **界面分批上线（ADR-0007 / ADR-0012）**：Phase 2.0 首批界面语言 `en` / `zh-CN` / `es`；其余 7 种界面语言（`zh-TW` / `ja` / `ko` / `fr` / `de` / `pt` / `ru`）在 Phase 2.1+ 上线；**藏文界面翻译后续按资源补充，不设固定排期**（缺失时回退 `zh-CN` / `en`）。藏文**内容**支持不受此限，见 §2.3。

---

## 3. 桌面端工程栈、全局快捷键、Deck 预设与崩溃恢复

### 3.1 前端工程栈（Accepted）
- **核心框架**：`React 19` + `TypeScript` + `Tailwind v4` + `Zustand`；
- **Doc（`.md`）**：Visual 模式采用 **`TipTap / ProseMirror`**，Source / Split 模式采用 **`CodeMirror 6`**（完整中文/日韩/藏文 IME 兼容）；
- **Sheet（`.csv`）**：**定制 HTML5 Canvas 虚拟网格**（仅绘制可视窗口，含公式角标、填充柄、选区聚合与藏文自适应行高）。（🧪 [ADR-0008](../adr.md#adr-0008)）：视口数据经 Tauri v2 `Channel` 二进制帧 + tile 预取传输，**60fps 保底、高刷设备尽力 120fps**；Canvas 之上叠加视觉隐藏的 ARIA `role="grid"` 镜像（当前视口 + 活动单元格），支持 VoiceOver / NVDA / Orca；
- **Deck（`.html`）**：`CodeMirror 6` + 隔离沙箱 `<iframe sandbox="allow-scripts">`（严格 CSP，禁用 Tauri `invoke` 特权）+ `postMessage` 白名单 Click-to-Inspect。

### 3.2 全局跨平台快捷键映射表

| 动作 | macOS | Windows / Linux |
|---|---|---|
| 命令面板（Command Palette） | `Cmd + Shift + P` | `Ctrl + Shift + P` |
| 插入 / 编辑链接（Doc） | `Cmd + K` | `Ctrl + K` |
| 统一打印预览 / 导出 PDF | `Cmd + P` | `Ctrl + P` |
| 保存当前文件 | `Cmd + S` | `Ctrl + S` |
| 打开待审 ChangeSet Diff | `Cmd + Shift + D` | `Ctrl + Shift + D` |
| 全文查找 / 替换 | `Cmd + F` / `Cmd + Option + F` | `Ctrl + F` / `Ctrl + H` |

| 撤销 / 重做 | `Cmd + Z` / `Cmd + Shift + Z` | `Ctrl + Z` / `Ctrl + Y` |
| Deck 从头 / 当前页全屏放映 | `F5` / `Shift + F5` | `F5` / `Shift + F5` |
| 放映控制（黑屏/白屏/总览/激光笔/双屏备注） | `B` / `W` / `G` / `L` / `S` | `B` / `W` / `G` / `L` / `S` |
| 关闭弹窗 / 退出放映 | `Esc` | `Esc` |

### 3.3 Deck 内置 6 种商务预设版式与主题扩展目录
- **6 种预设版式（`data-raben-layout`）**：`cover`（封面页）、`two-column`（双栏对比）、`media-split`（左图右文）、`kpi-grid`（KPI 大屏指标卡）、`chart-focus`（全幅数据图表页）、`closing`（致谢/联系页）；
- **Pro `ThemeProvider` 扩展结构**：桌面端商业主题包存放于闭源包 `apps/desktop/src/themes/<id>/`（含 `tokens.css` 与 `templates/*.html`），经 `raben-core` 的 `ThemeProvider` Trait 注入，零修改开源内核。

### 3.4 断电与崩溃草稿恢复（`.raben/recovery/`）
- **Doc / Deck**：输入空闲 `3 秒` 后去抖写入增量草稿文件 `.raben/recovery/<hash>.draft`；
- **Sheet**：每次 `SheetEditOverlay` 事务追加写入轻量命令日志 `.raben/recovery/<hash>.journal.jsonl`；
- 显式保存或正常关闭标签页时立即清理；异常崩溃重启检测到残留草稿时，弹出恢复提示条供用户一键恢复或丢弃。

---

## 4. 离线 Ed25519 授权、Soft Gate、签名分发与零遥测

### 4.1 离线 License 文件结构与验签（Accepted）
通过 MoR 平台（Paddle / Lemon Squeezy）完成全球收款与税务，激活时下发签名的离线凭证并存储于操作系统安全目录（不污染用户工作区）：

```json
{
  "version": 1,
  "key_id": "rf-ed25519-2026a",
  "license_id": "lic_01JFK8P9",
  "plan": "pro",
  "seats": 1,
  "holder_email": "founder@example.com",
  "issued_at": "2026-12-25T00:00:00Z",
  "updates_until": "2027-12-25T00:00:00Z",
  "signature": "ed25519_base64_signature_placeholder"
}
```
- **商业授权说明**：`Commercial License`（2 人以上组织）在零遥测前提下**基于诚信**，软件不做在线核验或人数探测；License 文件中的 `seats` 仅用于展示与发票。
- **密钥轮换**：客户端内置**公钥列表**（当前 + 下一把），License 携带 `key_id`；私钥存放于 KMS/HSM，签发服务不落盘明文私钥（详见契约 04 §5）。
- **永久回退保障**：桌面端内置 Ed25519 公钥离线验签，**断网永久可用**；订阅到期或买断满 1 年更新期后，已获取版本仍可永久运行全部 Pro 功能；
- **Soft Gate 体验（Accepted）**：Free 用户可**实时预览**所有 Pro 主题、透视表与 Brand Kit（品牌档案、封面模板、Logo 水印）效果；仅在执行最终 Pro 产物导出/批量流水线保存时弹出温和升级提示。`raben-core` 与单文件 HTML/PDF/XLSX/DOCX 导出永远无水印、无 License 检测。

### 4.2 跨平台打包与更新通道（Linux 矩阵、随包 CLI 持久路径与 Flatpak 自更新隔离）
> 完整的构建矩阵、签名密钥管理与发布流程见 [契约 04：工程化、测试与发布](./04-engineering-and-release-contract.md)。

- **桌面端**：macOS Universal `.dmg`（Developer ID 签名 + Notarization 公证）、Windows x64 / **arm64** `.msi`/NSIS（Authenticode 签名）、Linux **x64** `.AppImage` / `.deb` / **Flatpak**（Flathub，规避系统 WebKitGTK 版本碎片化；Linux `arm64` 桌面安装包留待 Phase 2.1+ 按需开放，降低首版双人团队交叉编译负担）；
  - **随包内嵌 CLI 与一键 MCP 宿主注册平台规则**：桌面安装包内置同版本 `raben` 可执行文件，Start Center 的 `MCP Bridge` 卡片提供“一键注册至 Claude Desktop / Cursor / Windsurf 并链接至 PATH”，并严格规避各平台临时挂载与沙箱陷阱：
    1. **macOS `.app`**：内嵌 `RabenFolio.app/Contents/MacOS/raben`（Tauri `bundle.externalBin`）必须独立附加 Hardened Runtime 签名（`codesign --options runtime`）以通过 Apple Notarization；PATH 软链优先写入用户态 `~/.local/bin/raben`（免 `sudo` 提权），MCP 宿主配置指向 `.app` 内或 `~/.local/bin/raben` 保持随应用自动更新同步；
    2. **Linux `.AppImage`**：严禁将运行时临时 FUSE 挂载路径（`/tmp/.mount_RabenXXXXXX/...`，关闭窗口即失效）写入 MCP 宿主配置！点击一键注册时，自动将内嵌静态 `raben` 二进制安装/原子更新至 `~/.local/bin/raben`（并在桌面端升级后启动时自动静默同步版本），MCP 宿主统一指向 `~/.local/bin/raben`；
    3. **Linux `Flatpak`**：宿主进程无法直接执行沙箱内 `/app/bin/raben`，一键注册自动写入 `flatpak run --command=raben dev.rabenfolio.RabenFolio mcp ...`（或导出静态 CLI 至 `~/.local/bin/raben`）；
    4. **Windows**：安装于 `%LOCALAPPDATA%\Programs\RabenFolio\raben.exe` 并写入当前用户级 `PATH`（无需管理员 UAC）。
  - **Flatpak 渠道隔离自更新**：`.dmg` / `.msi` / `.AppImage` 内置 **Tauri Ed25519 签名自动更新**；**Flatpak 构建产物在编译期禁用内置 `updater` feature**（因沙箱 `/app` 只读，更新统一由 Flathub / 系统软件中心托管，避免自更新报错）；
- **CLI / MCP（开源 `raben`）**：`crates.io`、`Homebrew` tap、GitHub Releases 静态二进制（macOS Universal、Windows x64/arm64、Linux musl **x64 & arm64** + `mimalloc` 自 Phase 1 起同步提供）与 MCP Registry 清单。

#### 4.2.1 自动更新、编译期时间戳与授权期限
- 更新清单（Tauri updater manifest）每个版本携带 `released_at`（UTC），同时桌面端二进制在**编译期嵌入常量 `RABEN_BUILD_RELEASED_AT`**。
- 客户端比较 `released_at` 与本机 License 的 `updates_until`：
  - `released_at ≤ updates_until`：正常提示 / 自动安装；
  - `released_at > updates_until`：**只提示，绝不自动安装**。提示文案明确说明“安装后 Pro 功能将锁定，可续费更新期或继续使用当前版本”，并要求用户二次确认；
  - 若过更新期用户绕过内置 Updater 手动下载安装了新版 `.dmg/.msi`，启动时按编译期 `RABEN_BUILD_RELEASED_AT > updates_until` 优雅降级为 Free 模式（绝不删除本地 License 文件），并在界面清晰展示续费入口与**可永久运行的最后历史版本下载链接**。
- 官网保留每个历史版本的签名安装包下载（至少 3 年），保证“永久回退”可以真正回退。
- 订阅（`$10/月`）用户的 `updates_until` 随续费滚动更新；Free 用户不受此规则影响。

### 4.3 隐私与默认零遥测不变式
- **默认 0 遥测、0 行为埋点、0 静默联网**；
- 全应用仅在用户显式点击“检查更新”或“激活 License”（或主动开启自动检查更新开关）时发起 HTTPS 请求；工作区文档、表格与提示词内容永远不离开用户设备。
