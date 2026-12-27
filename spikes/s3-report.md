# Spike S3 实测报告：内嵌 Typst PDF、沙箱安全、藏文排版与四合一合编体积包络（→ ADR-0004 / ADR-0012）

- **对应任务**：`P0-T3`（[实施计划](../docs/implementation-plan.md)）
- **关联决策与契约**：[ADR-0004](../docs/adr.md#adr-0004) · [ADR-0012](../docs/adr.md#adr-0012) · [契约 03 §1–§2](../docs/contracts/03-pipeline-i18n-shipping-contract.md)
- **原型代码与样张**：[`spikes/s3-typst/`](./s3-typst/Cargo.toml)（[`world.rs`](./s3-typst/src/world.rs) · [`md_to_typst.rs`](./s3-typst/src/md_to_typst.rs) · [`sandbox_and_tibetan.rs`](./s3-typst/tests/sandbox_and_tibetan.rs)）· [`spikes/s3-combined-envelope/`](./s3-combined-envelope/Cargo.toml)
- **测试日期**：2026-12-26（macOS Apple Silicon `aarch64-apple-darwin` + `cargo-zigbuild` 交叉编译 `x86_64-unknown-linux-musl`，`rustc 1.100.0`）

---

## 1. 结论摘要与 ADR-0004 / ADR-0012 裁决

| 验收项 | 量化目标 | 实测结果 | 判定 |
|---|---|---|---|
| **四合一 `musl` 单二进制体积**（Polars + `sqlparser` + Typst + ICU4X `bo` + 藏文字体 + `mimalloc`） | `≤ 35 MB` 拉伸 / **`≤ 55 MB` 上限** | `opt-level = 3`：**`76.43 MB`（超限）**；**`opt-level = "z"`：`49.91 MB`（`47.60 MiB`，`gzip -9 = 20.97 MiB`）** | **PASS（必须使用 `opt-level = "z"`）** |
| 24 页三语 `sample-report.md` 渲染耗时（`--release`，3 次中位数） | 20 页 `≤ 1,500 ms` | **`17.6 ms`**（`[16.5, 17.6, 42.2] ms`，`24` 页，`422,301 B`） | **PASS（快 ~85×）** |
| 200 条展示公式 `LaTeX → Typst math` 直转编译率 | `≥ 90%` | **`200 / 200 (100.0%)`**（经内嵌 Typst 0.15.1 逐条真实编译验证） | **PASS** |
| `TypstWorld` 沙箱与资源护栏 | 越界/符号链接/超时/页数限均报 `ERR_TYPST_SANDBOX_VIOLATION` | 全部 **`PASS`**（`#read("../../etc/passwd")`、越界符号链接、`max_pages`、`timeout_ms` 实测拦截） | **PASS** |
| 横向插页（`<!-- page: landscape -->`）与 `strict` 模式 | `pdfinfo` 确认横向页；`strict` 阻断降级 | **`Page 3: 841.89 × 595.276 pts (A4)`**；`strict: true` 输出 `ERR_RAW_HTML_DEGRADED` / `ERR_MERMAID_RENDERER_UNAVAILABLE` | **PASS** |
| 藏文 `ToUnicode` 提取与字体对比（`ADR-0012`） | 提取文本与原文一致，正文非 NFC 不改写 | **`Jomolhari-Regular.ttf` 严格逐字 `100%` 匹配（`0` 多余空格）**；`NotoSerifTibetan-Regular.ttf` 在 `pdftotext` 下存在元音后插空格与重码现象 | **已签收 `Jomolhari-Regular.ttf`** |

### 核心架构裁决与传递给 Phase 1/1.5 的硬性输入

1. **四合一 `raben` CLI Release 配置必须采用 `opt-level = "z"`（关键发现！）**：
   - `opt-level = 3` + `lto = "fat"` 下，裁剪版 Polars（~39 MB）+ Typst 0.15.1 + ICU4X `bo` + 完整藏文字体（~0.6 MB）+ `mimalloc` 合编后达 **`76.43 MB`**，超出 `55 MB` 工程上限 `+21.43 MB`；
   - 切换为 **`opt-level = "z"`**（保留 `lto = "fat"`、`codegen-units = 1`、`strip = "symbols"`、`panic = "abort"`）后，未压缩体积骤降至 **`49.91 MB`（净减 `26.52 MB` / `-34.7%`）**，`gzip -9` 仅 **`20.97 MiB`**，稳落 **`≤ 55 MB` 工程上限内（余量 `+5.09 MB`）**。
   - **Phase 1 进一步优化建议**：在根 `Cargo.toml` 使用 `[profile.release] opt-level = "z"` 作为全局基线，仅对百万行计算热点 crate（如 `polars-compute` / `polars-ops`）按需覆写 `opt-level = 2/3`，在保住 `≤ 55 MB` 体积包络的同时最大化计算吞吐。
2. **藏文默认字体倾向推荐 `Jomolhari-Regular.ttf`（待 `P0-T5` 轨道 B 母语用户评审签收）**：
   - 同样经过 Typst 0.15.1 排版与 Poppler `pdftotext` 提取，`Jomolhari-Regular.ttf`（OFL-1.1，未裁剪全区段，~`2.2 MB`）输出完全干净无噪声（`'ཨོཾ་མ་ཎི་པདྨེ་ཧཱུྃ'`、`'སློབ་གྲྭ'` 逐字精确还原）；
   - `NotoSerifTibetan-Regular.ttf`（hinted TTF，~`599 KB`）被 `pdftotext` 在每个带元音音节后插入空格（`'བོ ད་ཡི ག་'`、`'སློ བ་གྲྭ'`）并在独立组合标记旁重复输出（`'ུ ུ'`、`'ྭྭ'`、`'ཱཱ'`）。
   - 注意：改用 `Jomolhari` 后二进制增量仅约 `+1.6 MB`（`49.91 MB → ~51.5 MB`），仍在 `55 MB` 上限内。
3. **`typst 0.15.1` 关键工程要点（已落地）**：
   - `typst::World` 要求 `Send + Sync`（需使用 `Mutex` 而非 `RefCell`），`PagedDocument` 位于 `typst-layout` crate，`Library::default()` 需导入 `typst::LibraryExt`，`FileId::new` 接收 `RootedPath::new(VirtualRoot::Project, ...)`；
   - `LaTeX → Typst math` 中，adjacent letters 必须拆分隐式乘法（如 `mc → m c`、`ab → a b`），`\partial` / `\cap` / `\hbar` 在 Typst 0.15.1 中对应 `partial` / `inter` / `planck`。

---

## 2. 四合一单二进制 `x86_64-unknown-linux-musl` 体积实测

通过本机 `cargo zigbuild --target x86_64-unknown-linux-musl` 交叉编译生成静态链接、已剥离符号的 Linux ELF 可执行文件（`file` 校验：`ELF 64-bit LSB executable, x86-64, version 1 (SYSV), statically linked, stripped`），4 个核心子系统（Polars SQL、`typst` PDF、`icu_collator` `bo` 排序、`include_bytes!` 藏文字体）均通过 `main()` CLI 分支真实调用，防止 fat-LTO 死代码消除：

| 构建配置 | 未压缩字节数 | 未压缩 MB（十进制） | 未压缩 MiB | `gzip -9` 体积 | 距 55 MB 上限 | 链接耗时 |
|---|---:|---:|---:|---:|---:|---:|
| `opt-level = 3` (`--release`) | `76,432,920 B` | **`76.43 MB`** | `72.89 MiB` | `29.96 MiB` | **`+21.43 MB`（超限）** | `3m 33s` |
| **`opt-level = "z"` (`--profile size-opt`)** | **`49,912,600 B`** | **`49.91 MB`** | **`47.60 MiB`** | **`20.97 MiB`** | **`-5.09 MB`（达标）** | **`2m 53s`** |

- **`opt-level = "z"` 收益**：净减 **`26,520,320 B`（`-26.52 MB` / `-34.7%`）**。
- **体积对比参照**：`P0-T1` 单独裁剪版 Polars（`opt-level = 3`）为 `39.03 MB`；`P0-T3` 四合一（`opt-level = "z"`）仅增加 **`+10.88 MB`** 即完整装下 **Typst 0.15.1 + ICU4X `bo` 排序 + 599 KB 藏文字体**。

---

## 3. 24 页三语基准报告与 200 条公式直转验证

- **输入语料**：[`spikes/fixtures/sample-report.md`](./fixtures/sample-report.md)（含中英藏三语、GFM 表格、特殊字符防注入测试表、3 个 Mermaid 图块、200 条展示公式、横向插页与超白名单 `<div style="...">`）
- **`--release` 实测 JSON 输出**（`cargo run --manifest-path spikes/s3-typst/Cargo.toml --release`）：
  - 总页数：**`24` 页**（`pdfinfo` 实测 `Page 3 size: 841.89 x 595.276 pts (A4)` 为横向插页）
  - PDF 体积：**`422,301 B`（`412.4 KiB`）**
  - 3 次渲染耗时：**`[16.46, 17.62, 42.20] ms`，中位数 `17.62 ms`**（目标 `≤ 1,500 ms`）
  - 展示公式直转并经 Typst 真实编译：**`200 / 200 (100.0%)`，`0` 失败**
  - Mermaid 占位框：`3` 处（触发 `W_MERMAID_NOT_RENDERED`，`strict: true` 时升为 `ERR_MERMAID_RENDERER_UNAVAILABLE`）
  - 超白名单 HTML 降级：触发 `W_RAW_HTML_DEGRADED`（`strict: true` 时升为 `ERR_RAW_HTML_DEGRADED`）
- **Mermaid 策略结论**：在无浏览器环境下，默认输出等宽源码占位框并附 `W_MERMAID_NOT_RENDERED`（`--strict` 报错）已完整闭环；后续 Phase 1.5 可按契约 03 §1.1 评估纯 Rust Mermaid 渲染器覆盖 flowchart/sequence。

---

## 4. 藏文排版对比样张与 `ToUnicode` 实测（`ADR-0012`）

| 字体候选 | 授权与文件大小 | 生成样张（本地 gitignored） | 页数 | PDF 字节 | 编译耗时（release） | `pdftotext` `ToUnicode` 提取表现 |
|---|---|---|---:|---:|---:|---|
| **`Jomolhari-Regular.ttf`** | OFL-1.1（`2.2 MB`） | `spikes/s3-typst/target/samples/tibetan-jomolhari.pdf` | `3` | `203,528 B` | **`32.3 ms`** | **严格逐字 `100%` 一致（`0` 多余空格）** |
| `NotoSerifTibetan-Regular.ttf` | OFL-1.1（`599 KB`） | `spikes/s3-typst/target/samples/tibetan-noto_serif_tibetan.pdf` | `3` | `197,042 B` | `56.4 ms` | Poppler 在带元音音节后插入空格、孤立组合标记重复 |

- **Slug 守栏实测**：标题 `བསྐྱེད་རྫོགས་སྤྲུལ་སྐུའི་ཁ་བྱང་དཔེ་མཚོན།` 经 `tibetan_safe_slug` 输出 `བསྐྱེད་རྫོགས་སྤྲུལ་སྐུའི་ཁ་བྱང་དཔེ་མཚོན`，完整保留 `\p{L}\p{M}\p{N}` 组合元音/下加字与 tsheg `་`；磁盘正文非 NFC 码点（`ཧཱུྃ` / `ཧཱུྃ`）保持原样不改写。
- **评审签收（`P0-T5` 轨道 B，2026-12-27）**：
  - [x] 已由 Raben 对比 `tibetan-jomolhari.pdf` 与 `tibetan-noto_serif_tibetan.pdf` 首页 `180 DPI` 样张并确认选用 **候选 A：`Jomolhari-Regular.ttf`（OFL-1.1，默认随包内置）**。

---

## 5. 质量门禁验证

- `cargo fmt --manifest-path spikes/s3-typst/Cargo.toml --check` & `s3-combined-envelope`：**`0` 差异**
- `cargo clippy --all-targets -- -D warnings`（`s3-typst` 与 `s3-combined-envelope`）：**`0` 告警**
- `cargo test --manifest-path spikes/s3-typst/Cargo.toml --release`：**`5/5 passed`（`0.38s`）**
  1. `blocks_parent_dir_read_and_escaping_symlink`
  2. `enforces_max_pages_and_timeout_limits`（含真实 `timeout_ms: 1` 触发验证）
  3. `escapes_untrusted_typst_directives_in_markdown`
  4. `converts_sample_report_with_degradation_and_high_formula_rate`（含 `strict: true` 双错误码验证）
  5. `preserves_tibetan_slug_marks_and_tounicode_extraction`（`Jomolhari` 严格逐字匹配）

---

## 6. 三平台 CI 与真机 PDF 一致性复核（ADR-0004）

- **复核日期**：2026-12-27（`rust-ci` Run `52067658538`，固定 `SOURCE_DATE_EPOCH=1700000000`）
- **三平台确定性导出矩阵**（`scripts/verify_cross_platform_export.py`）：

| 平台 | 架构 | `report.html` SHA-256 | `slides.html` SHA-256 | `pdf_pages` / `pdf_bytes` |
|---|---|---|---|---|
| macOS (`Darwin`) | `arm64` | `f6de46f5e02b…7beabc` | `64bc2b378833…56b17a` | `1` / `26,120 B` |
| Linux (`ubuntu-latest`) | `x86_64` | `f6de46f5e02b…7beabc` | `64bc2b378833…56b17a` | `1` / `26,120 B` |
| Windows (`windows-latest`) | `AMD64` | `92c4def05e5d…420c4d` | `7d9a2cf45595…efb0f55` | `1` / `26,120 B` |

- **PDF → PNG 像素级视觉回归**（`scripts/verify_pdf_visual_regression.py`，阈值 `0.5%`）：macOS 与 GitHub `ubuntu-latest` 实测均通过（`doc_report` 与 `sheet_table` 双样张）。
- **交互式 CJK + 藏文 PDF 真机目视核验**：macOS（`PingFang.ttc` + `Jomolhari-Regular.ttf`）与 Windows 11 物理机（`PC-DOULABEN`，`msyh.ttc` + `Jomolhari-Regular.ttf`）导出样例均经 `pdftoppm` 光栅化人工确认，英文、中文、藏文及 `cite:` 血缘行清晰渲染、零方框。
