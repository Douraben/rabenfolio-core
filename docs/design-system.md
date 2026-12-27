# RabenFolio 视觉与桌面设计系统规范（Brand · Theme Tokens v1.4.1 · UI Blueprint v1.5）

> 所属体系：[设计文档总览](./README.md) · 主规范：[产品与架构设计规格书 v1.0](./architecture.md) · 决策依据：[ADR-0008](./adr.md#adr-0008) / [ADR-0009](./adr.md#adr-0009) / [ADR-0011](./adr.md#adr-0011)  
> 关联资产：主题 SSOT [`assets/themes/tokens.json`](../assets/themes/tokens.json) · 品牌物理资产清单 [`assets/branding/README.md`](../assets/branding/README.md) · 交互原型 [`desktop-ui-preview.html`](./prototypes/desktop-ui-preview.html) · 全景架构图 [`architecture-diagram.html`](./prototypes/architecture-diagram.html)  
> 自动化门禁：`python3 scripts/build_tokens.py --check` · `python3 scripts/check_contrast.py`（8 套主题 × 64 项 = **512 项色彩校验** + HTML/ARIA 静态门禁）

---

<a id="brand-identity"></a>
## 1. 官方品牌标识与色彩边界（Brand Identity & Color Isolation）

- **全球唯一产品命名**：产品与桌面应用名称在全部语种界面、启动中心、字标与安装包中统一固定为 **`RabenFolio`**，不分语种另设本地化名称。
- **官方定稿标识**：**曜石折纸渡鸦 · 黑曜晶体棱光（Obsidian Crystal Origami Raven）**。多层深色火山黑曜石折纸切面构成向右振翅飞翔的渡鸦，扬起的主翼由**三片阶梯折纸页**叠合而成（分别隐喻 `Doc .md`、`Sheet .csv` 与 `Deck .html`），仅在折缝深处透出克制的“紫 → 靛 → 冰蓝”光学棱光，视觉质感对标 Obsidian / Linear / Raycast。
- **品牌色与界面主题色严格解耦**：
  - 渡鸦折缝中的“紫 → 靛 → 冰蓝”棱光属于**品牌识别色**，仅出现在应用图标、启动页与品牌物料中，**绝不进入界面组件色板**；
  - 8 套官方主题（§2）属于**功能界面色**，Logo 绝不随界面主题染色；单色托盘、页脚或水印场景一律使用 [`assets/branding/svg/logo-mono.svg`](../assets/branding/svg/logo-mono.svg) 配合 `currentColor`。默认暗色主题 `black-thangka` 的藏式鎏金强调色（`#D4A24C`）与 Logo 冷色晶体棱光构成冷暖互补官方组合。
- **全尺寸资产使用与命名空间规范**（完整文件清单见 [`assets/branding/README.md`](../assets/branding/README.md)）：
  - **桌面安装包与任务栏**：macOS 使用 `icon.icns`（HIG `824×824` 内缩圆角矩形），Windows 使用 `icon.ico`，Linux 使用 `icon-16..512.png`；其中 `16px / 32px` 采用像素对齐的简化三折面高对比度专绘版，确保浅/深色任务栏均清晰锐利；
  - **矢量与字标**：`logo-mark.svg`（带黑曜石底板，`≥ 48px`）、`logo-glyph.svg`（无底板透明全彩渡鸦）、`wordmark-dark.svg` / `wordmark-light.svg`（全闭合 `<path>` 转曲横版字标，零本地字体依赖）；所有 SVG `<defs>` 渐变与滤镜 ID 严格按文件名前缀隔离（`rfMark-*`、`rfGlyph-*`、`wmDark*`、`wmLight*`），由 [`scripts/check_doc_links.py`](../scripts/check_doc_links.py) 在 CI 强制守护同页内联零冲突；
  - **方案 1 商标保留边界**：`assets/branding/` 在官方公开开源仓中仅作只读文档展示镜像，通过 `Cargo.toml` `exclude` 从 `crates.io` 源码包物理剔除，并由根 [`NOTICE`](../NOTICE) 保留 100% 商标与品牌著作权。

---

<a id="theme-tokens"></a>
## 2. 官方 8 套主题与语义 Token 规范（Theme Tokens v1.4.1）

### 2.1 官方 8 套主题矩阵与系统跟随策略

首次启动自动跟随操作系统深浅色偏好——系统暗色默认启用 **`black-thangka`（曜石唐卡）**，系统浅色默认启用 **`lapis-sand`（藏蓝暖沙）**。Tauri 桌面端与 `raben deck build --theme <id>` 离线编译产物共享同一份 Token 定义：

| 中文名 | 英文名 | Theme / CLI ID | 模式 | 商业分层 | 品牌原色参考卡 |
|---|---|---|---|---|---|
| **☾ 曜石唐卡** | Black Thangka | `black-thangka` | Dark（默认暗色） | Free | `#0F1012` `#1C1E24` `#D4A24C` `#38A89D` `#E05A5A` |
| **藏蓝暖沙** | Lapis Sand | `lapis-sand` | Light（默认浅色） | Free | `#00427C` `#006DA1` `#80B7DE` `#F08160` `#EDD1B9` |
| **珍珠雪雾** | Pearl Mist | `pearl-mist` | Light | Free | `#0068A7` `#61B0D3` `#F1F0F8` `#6C84B1` `#F8B5B5` |
| **晴空暖阳** | Plateau Sun | `plateau-sun` | Light | Pro | `#0068BA` `#00A8E9` `#91D5F1` `#CFDFEF` `#F1BB3E` |
| **青岚旧影** | Azure Dusk | `azure-dusk` | Light | Pro | `#0B528D` `#CFD1DE` `#5A97CA` `#7CA5E8` `#F18765` |
| **松石茶白** | Jade Tea | `jade-tea` | Light | Pro | `#008C8D` `#F3F9F1` `#81CAC4` `#202F39` `#D4A24C` |
| **绛红象牙** | Crimson Ivory | `crimson-ivory` | Light | Pro | `#4A010A` `#FCEFE8` `#B05B24` `#D4A24C` `#008C8D` |
| **艾青黑橡** | Sage Oak | `sage-oak` | Light | Pro | `#202F39` `#DAE9D2` `#8AB04D` `#FEFFEF` `#F2ECDE` |

### 2.2 单一数据源（SSOT）生成管线

- **唯一数据源**：[`assets/themes/tokens.json`](../assets/themes/tokens.json)
- **自动生成产物**（严禁手改，执行 `python3 scripts/build_tokens.py` 同步，CI 执行 `--check` 拦截漂移）：
  1. [`assets/themes/tokens.css`](../assets/themes/tokens.css)：同时输出 `:root[data-theme="<id>"]` 与局部作用域选择器 `[data-rf-theme="<id>"]`；
  2. [`assets/themes/tokens.typ`](../assets/themes/tokens.typ)：供内嵌 Typst PDF 排版管线直接读取的 `#let rf-themes` 字典；
  3. [`docs/prototypes/desktop-ui-preview.html`](./prototypes/desktop-ui-preview.html) 与 [`docs/prototypes/architecture-diagram.html`](./prototypes/architecture-diagram.html) 内嵌主题块。

### 2.3 语义变量职责与防误用铁律

所有前端组件与导出模板**只能引用 `--rf-*` 语义变量**，严禁硬编码 HEX/RGB 或用半透明 `opacity-*` 衰减文字对比度：

- **表面与边框**：`--rf-topbar-bg`、`--rf-bg-canvas`、`--rf-bg-sidebar`、`--rf-bg-elevated`；`--rf-border-subtle` **仅限**面板分割线与表格网格等装饰性分隔；输入框、下拉框、按钮等交互控件边界**必须**使用 `--rf-border-control`（三种表面上均 `≥ 3.0:1`），无底色活跃选中框/单元格框（`.rf-cell-selected`）**必须**使用 `--rf-accent-text` 描边。
- **文字层级**：`--rf-topbar-text`（顶栏菜单须保持 100% 不透明）、`--rf-text-primary`、`--rf-text-secondary`（在三种表面及叠加 `--rf-accent-soft` 的胶囊背景上均 `≥ 4.5:1`）。
- **强调色三件套**（填充与文字物理分离，杜绝浅色暖橙/暖黄作文字色导致对比度失格）：

| 主题 ID | `--rf-accent`（仅填充底色） | `--rf-accent-text`（强调文字/链接/选中描边） | `--rf-on-accent`（填充块上的文字） |
|---|---|---|---|
| `black-thangka` | `#D4A24C` | `#D4A24C` | `#12110E` |
| `lapis-sand` | `#F08160` | `#B03511` | `#162638` |
| `pearl-mist` | `#0068A7` | `#0068A7` | `#FFFFFF` |
| `plateau-sun` | `#F1BB3E` | `#85600A` | `#1C1608` |
| `azure-dusk` | `#F18765` | `#B03710` | `#182436` |
| `jade-tea` | `#008283` | `#007374` | `#FFFFFF` |
| `crimson-ivory` | `#B05B24` | `#994F1F` | `#FFFFFF` |
| `sage-oak` | `#5D7D2D` | `#4F6A26` | `#FFFFFF` |

- **三格式识别色**：`--rf-fmt-doc`（`.md`）、`--rf-fmt-sheet`（`.csv`）、`--rf-fmt-deck`（`.html`），在三种表面上均 `≥ 3.0:1`，仅用于圆点与图标（标签文案采用“格式色圆点 + `--rf-text-primary`”）。
- **Diff 审阅与涨跌语义色**：`--rf-diff-add-bg` / `--rf-diff-add-fg`、`--rf-diff-del-bg` / `--rf-diff-del-fg`（前景在 Diff 底色及全部三种表面上均 `≥ 4.5:1`）。
- **顶栏 MCP 状态胶囊**：`--rf-topbar-mcp-bg` / `--rf-topbar-mcp-fg`（仅用于顶栏；旧名 `--rf-mcp-*` 作为兼容别名保留至 v2.0）。
- **纸张表面与暗色主题纸面重映射**：`--rf-paper-bg` / `--rf-paper-ink` / `--rf-paper-muted` / `--rf-paper-border` 统一由 SSOT 管理；**当活动主题为暗色主题时，浅色 `Page A4` 纸张卡片、`Ink-Saver` 省墨打印及 Typst PDF 内的图表与涨跌语义表格自动作用域重映射至默认浅色主题 `lapis-sand`**（HTML 局部注入 `data-rf-theme="lapis-sand"`，确保纸面图形 `≥ 3.0:1`、文本 `≥ 4.5:1`）。
- **6 色分类图表色板**：`--rf-chart-1` ~ `--rf-chart-6` 在 `bgElevated`、`bgCanvas` 与打印纸面上均 `≥ 3.0:1`，任意两色 CIE76 `ΔE ≥ 10`（红/绿色弱模拟 `ΔE ≥ 8`）；超过 6 个系列时必须叠加线型或点形编码，严禁循环撞色。

---

<a id="desktop-ui-blueprint"></a>
## 3. 桌面端 UI 视觉骨架与核心视图（Desktop UI Blueprint v1.5）

### 3.1 窗口外壳与三栏布局规格

借鉴 LibreOffice 的清晰功能分区与现代生产力工具的高密度极简质感（完整可交互原型见 [`desktop-ui-preview.html`](./prototypes/desktop-ui-preview.html)）：

| 区域 | 锁定尺寸 | 核心职责与交互约定 |
|---|---|---|
| **顶部原生标题栏** | 高 `40px`（`h-10`） | 左侧窗口控制灯、曜石折纸渡鸦徽标、100% 不透明原生菜单栏（`File · Edit · View · Data · Delivery · Agent · Help`）；右侧实时 `MCP Ready · N pending` 胶囊（`aria-live="polite"`，点击直达 Diff 审阅）、`Print`（`Ctrl/Cmd + P`）与主按钮 `Export PDF`。 |
| **上下文精简工具栏** | 单行紧凑 | Start 页自动隐藏；随激活标签页切换 Doc（标题/粗斜体/表格/Mermaid/KaTeX/批注、`Brand Kit`、`Flow \| Page A4`）、Sheet（`$`/`%`/`,`/冻结首行/AutoFilter/排序、`Export .xlsx`）、Deck（`16:9 \| 4:3`、`Preview \| Split Code`、`Click-to-Inspect`、`Brand Kit`、**`▶ F5 放映`**）。 |
| **Sheet 专属公式栏** | 仅 Sheet 显示 | 名称框（如 `D7`）+ `fx` + 公式输入栏 + 确认按钮 + Sidecar 纯净落盘提示徽标；检测到外部 CSV 篡改漂移时在网格上方弹出**三选一漂移处理条**（按公式重算 / 保留磁盘值并停用公式 / 定位单元格检查）。 |
| **左栏 Sidebar** | `224–240px` | Start 页隐藏。Doc 显示文件树 + 章节大纲；Sheet 显示文件树 + Polars 列 Schema；Deck 自动切换为 **Slide Sorter 幻灯片缩略图列表**。 |
| **中栏 Main Stage** | `flex-1 min-w-0` | 顶部 `36px` 格式色圆点多标签栏（`role="tablist"` + `role="tab" aria-selected`）；主画布区承载编辑器/网格/沙箱预览、`Pending ChangeSet` 快捷横幅与可点击跳回源 CSV 单元格的 **`data-raben-cite` 数字血缘徽标**。 |
| **右栏 Inspector** | `256–288px` | Start 页隐藏。固定三标签：**`Inspector` | `Review` | `Comments`**（属性与页面设置、ChangeSet 操作队列、W3C `TextQuoteSelector` 非侵入式批注）。 |
| **底部状态栏** | 高 `28px`（`h-7`） | 动态汇总指标：Doc 字数/Token 估算；Sheet 总行列、Sidecar 公式数与选区 `SUM / AVG / n` 即时聚合；Deck 页码、比例与离线包体积。 |

### 3.2 五大核心弹窗与沉浸覆盖层

1. **Start Center（启动中心）**：居中渡鸦主标、三格式新建卡片（Doc `.md` / Sheet `.csv` / Deck `.html`）、最近卷宗列表（`Recent Folios`）以及 **`MCP Bridge` 一键宿主注册卡片**（按 macOS/Windows/Linux AppImage/Flatpak 持久安全路径写入 `~/.local/bin/raben` 或 `flatpak run`，零终端门槛接入 Claude Desktop / Cursor / Windsurf）。
2. **MCP ChangeSet Diff 审阅弹窗**：展示 `SHA-256 + Commit Journal` 与 `(CSV, .meta.json)` 原子对状态；顶部置顶**安全审计摘要栏**（涉及文件数 / 新增外链数 / 新增主动脚本数 / 零宽与双向控制符数）；超过 `1,000` 行或 `2 MiB` 的大表自动切换为**结构化 Diff 视图**（Schema 变更 + Sidecar 公式 Diff + 聚合 Δ + 虚拟化差异样本行）；支持按文件拆单剔除（Split）并在导致下游暂存产物失配时阻断告警。
3. **三格式统一打印预览（`Ctrl/Cmd + P`）**：左画布实时渲染真实比例阴影纸张（支持 `75% / 100%` 缩放与 `单页 / 双页对开`）；右控制栏集成 `DOC / SHEET / DECK` 切换、`Brand Kit` 选择及专属护栏（Sheet **大表防误打护栏** `> 2,000` 行自动限定当前筛选/选区；Deck **省墨浅色打印 `Ink-Saver`** 自动重映射 `lapis-sand` 高对比色板）。
4. **Deck 全屏放映（`F5`）与双屏演讲者视图（`S`）**：全部覆盖层分支均声明 `role="dialog" aria-modal="true"` 并启用 `Tab` 焦点陷阱与退出焦点恢复；双屏演讲者视图的**外层演播控台与备注区固定绑定 `data-rf-theme="black-thangka"`**（确保在全部 8 套主题下均具备 `16.4:1` 暗房高可读性），仅当前页与下一页幻灯片视口挂载文档当前主题。
5. **设置 › 品牌（Brand Kit · Pro Soft Gate）**：左列管理本地多品牌档案（存系统应用数据目录，不污染工作区 Git），右列配置浅/深色双版 Logo、主色对比度自动校准（明示调整后 HEX）、4 款封面模板、法务页脚、斜纹水印及 Doc/Sheet/Deck 三联实时缩略预览；Free 用户可完整预览编辑，仅在最终导出套用时温和引导升级。

### 3.3 视觉与安全实现硬约束

- **最小字号 `12px`**：所有桌面 UI 文案、单元格、徽标与 SVG 图表刻度字号不低于 `12px`（`check_contrast.py` 静态拦截 `< 12px`）。
- **等宽对齐数字**：KPI、金额、行号、公式坐标、时间戳与 Token 估算统一启用 `tabular-nums`。
- **预览特权隔离**：Deck/HTML 预览严格运行在无 Tauri `invoke` 权限 + 严格 CSP 的隔离沙箱 `<iframe sandbox="allow-scripts">` 中，零运行时外链 CDN。

---

<a id="accessibility-invariants"></a>
## 4. 无障碍不变式与 Phase 2.0 实现清单

### 4.1 桌面端无障碍不变式

| 维度 | 强制工程规则 |
|---|---|
| **焦点可见** | 所有可交互控件必须提供 `:focus-visible` 焦点环：`2px solid var(--rf-accent-text)`（`outline-offset: 2px`），严禁无替代样式的 `outline: none` |
| **键盘环与焦点陷阱** | 三栏骨架支持 `F6` / `Shift+F6` 循环切换（Sidebar → Main Stage → Inspector → 状态栏）；所有弹窗及 `F5` 全屏放映覆盖层声明 `role="dialog" aria-modal="true"`，打开时锁定 `Tab` 焦点环，`Esc` 关闭后焦点精确还原至触发按钮 |
| **Canvas 虚拟网格** | 叠加视觉隐藏的 ARIA `role="grid"` DOM 镜像（当前视口 + 活动单元格），同步 `aria-rowindex` / `aria-colindex` / `aria-rowcount`（[ADR-0008](./adr.md#adr-0008)） |
| **读屏语义与非颜色独立** | 标签栏使用 `role="tablist"` + `role="tab" aria-selected`；顶栏 MCP 待审胶囊使用 `aria-live="polite"`；格式识别圆点必须伴随文字或 `aria-label` |
| **减少动效与高对比模式** | 响应 `prefers-reduced-motion: reduce` 关闭过渡与步进动画；响应 Windows `forced-colors: active` 使用系统高对比色关键字 |
| **系统缩放与单键作用域** | `200%` 系统缩放下零截断重叠；`B / W / G / L / S` 等单字母放映快捷键仅在全屏放映覆盖层激活时生效（WCAG 2.1.4） |
| **图表无障碍与免 OCR 语义** | 导出 `<svg>` 默认内嵌 `role="img" aria-labelledby`、`<title>` 与结构化数据摘要 `<desc>`，折线图叠加实线/虚线/点形冗余编码 |

### 4.2 设计与前端落地状态清单

- [x] 全尺寸应用图标（含 16/32px 像素对齐专绘版、`.ico`、`.icns`）、全转曲字标、无底板 `logo-glyph.svg` 与跨文件 SVG `<defs>` ID 隔离（CI `check_doc_links.py` 守护）
- [x] 8 套主题 `tokens.json` SSOT（含 `--rf-paper-*` 纸面 Token）与 `check_contrast.py` **64 项/主题（共 512 项）+ HTML/ARIA 静态门禁**
- [x] 双离线交互原型（[`desktop-ui-preview.html`](./prototypes/desktop-ui-preview.html)、[`architecture-diagram.html`](./prototypes/architecture-diagram.html)）全量对齐 Brand Kit、外部漂移条、Diff 安全摘要、`data-raben-cite` 血缘跳源、暗色纸面 `lapis-sand` 映射、双屏演讲者暗色控台与完整 `dialog`/`tablist` ARIA 语义
- [ ] Phase 2.0 Tauri React 生产组件库落地：`F6` 三栏焦点调度器、百万行结构化 Diff 虚拟滚动组件与 Typst 4 款正式封面模板
