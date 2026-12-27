# 契约 02：ChangeSet 状态机、16 个 MCP Tools Schema、错误码与本地 IPC 协议

> 所属规范：[RabenFolio 架构设计规格书 v1.0](../architecture.md)  
> 文档状态：**v1.0 · Accepted** · 修订日期：2026-12-25 · 适用阶段：`Phase 1`（`raben-core` / `raben-mcp` / `raben-ipc`）  
> 相关决策：[ADR-0006 提交日志与工作区锁](../adr.md#adr-0006) · [ADR-0010 安全加固](../adr.md#adr-0010) · [ADR 索引](../adr.md)

---

## 1. ChangeSet JSON Schema 与生命周期状态机

### 1.1 状态机
```text
pending ──(Accept: 提交日志四阶段完成)──► accepted
   │
   ├──(Reject / Agent 调用 changeset_discard)─► rejected
   ├──(磁盘基线被外部修改)────────────────► stale ──(MD 非重叠 Rebase)──► pending
   ├──(split 拆单)────────────────────────► superseded（指向新生成的子 ChangeSet）
   └──(超过 expires_at 未处理)────────────► expired
```
- 默认 `expires_at` 为创建后 `7` 天（可通过 `workspace.toml` 调整），过期后不自动删除，仍可查看历史审计或手动丢弃。
- **乐观版本号 `rev`**：每次追加、拆单或状态变更时 `rev += 1`；写入方必须持有工作区写锁并比较 `rev`，冲突返回 `ERR_CHANGESET_REV_CONFLICT`（可重试），见 §5。
- **拆单**：`split` 产生两个新 ChangeSet（保留部分 + 剔除部分），原 ChangeSet 置为 `superseded` 并记录 `superseded_by: [..]`，以保证审计链不断。

### 1.2 ChangeSet JSON 完整示例（`.raben/changesets/<id>.json`）

```json
{
  "version": 1,
  "changeset_id": "cs_01JFK9V2",
  "created_at": "2026-12-25T10:10:00Z",
  "updated_at": "2026-12-25T10:11:12Z",
  "expires_at": "2027-01-01T10:10:00Z",
  "actor": {
    "kind": "mcp",
    "client": "claude-desktop"
  },
  "summary": "更新 Q4 销售汇总公式、执行摘要与董事会离线 Deck",
  "status": "pending",
  "rev": 3,
  "base_hashes": {
    "data/sales.csv": "sha256:3b81e02d0000000000000000000000000000000000000000000000000000e02d",
    ".raben/meta/sheets/data/sales.csv.meta.json": "sha256:4a90b12c0000000000000000000000000000000000000000000000000000b12c",
    "report.md": "sha256:9f2c41a8000000000000000000000000000000000000000000000000000041a8"
  },
  "operations": [
    {
      "op_id": "op_01",
      "kind": "csv_cell_formulas",
      "target_path": "data/sales.csv",
      "formulas": {
        "D7": "=SUM(D2:D6)",
        "E7": "=AVERAGE(E2:E6)"
      },
      "recalculate": true
    },
    {
      "op_id": "op_02",
      "kind": "md_section_patch",
      "target_path": "report.md",
      "section_id": "h2:executive-summary#0",
      "expected_section_sha": "sha256:51d0aa9e00000000000000000000000000000000000000000000000000000000",
      "mode": "replace",
      "content": "## 1. 季度执行摘要\n\n本季度全球营收 **$48.4M**（同比增长 **24.8%**）。"
    },
    {
      "op_id": "op_03",
      "kind": "blob_output",
      "target_path": "deck/q4-board-deck.html",
      "blob_rel_path": "blobs/op_03",
      "sha256": "sha256:c7a488f1000000000000000000000000000000000000000000000000000088f1",
      "byte_size": 188416,
      "depends_on": ["op_01", "op_02"],
      "provenance": {
        "tool": "deck_build_and_export",
        "inputs": { "report.md": "staged@op_02", "data/sales.csv": "staged@op_01" }
      },
      "invalidated": false
    }
  ]
}
```

| `operations[].kind` 枚举 | 含义 |
|---|---|
| `md_section_patch` | 按 `section_id` 替换 / 前插 / 后插 / 删除 Markdown 章节 |
| `csv_cell_formulas` | 写入 Sidecar 单元格公式并按需重算物化结果至目标 CSV |
| `csv_cascade_recalc` | 上游被引用 CSV 变更时，由内核自动追加的下游跨表公式级联重算（契约 01 §6.6） |
| `csv_transform` | 筛选 / 清洗 / 派生列 / 聚合写回或输出新 CSV |
| `html_block_patch` | 按 `data-raben-block` 或 CSS 选择器局部更新 HTML |
| `blob_output` | `office_convert` / `deck_build_and_export` 的二进制或编译产物暂存 |
| `file_create` | 新建文件或整体替换（`workspace_propose_file`；目标已存在且未声明 `overwrite` 时报 `ERR_FILE_EXISTS`） |
| `file_delete` | 显式标记删除（Accept 前先生成可恢复快照） |

### 1.2.1 ChangeSet 内部失效与物化缓存
- **物化缓存**：Staged Overlay 不再在每次读取时从头重放。每个 op 执行后，把受影响文件的结果按内容寻址缓存到 `.raben/cache/overlay/<changeset_id>/<op_id>/`；后续读取只重放“最后一个缓存点之后”的 op。缓存随 ChangeSet 终态一起清理。
- **缓存上限**：总量受 `workspace.toml` `[cache] overlay_max_bytes`（默认 2 GiB）约束，超出时按 LRU 淘汰最旧的缓存点（淘汰后只是重放变慢，不影响正确性）。单个文件超过 64 MiB 时不做逐 op 全量副本，改为只缓存“基线快照引用 + 该 op 的增量”（CSV 为行级补丁 / 列变换表达式），避免大表每次操作复制一份。
- **下游失效与跨表级联**：追加的 op 修改了某个 `blob_output` 的 `provenance.inputs` 所引用的文件时，该 blob 被置为 `invalidated: true`（Accept 前须重新生成或剔除，否则返回 `ERR_CHANGESET_BLOB_INVALIDATED`）；若修改了被其他 CSV 跨表公式引用的上游 CSV，内核按 `formula-deps.json` 自动追加或刷新下游 `csv_cascade_recalc` 操作（契约 01 §6.6）。
- **数据文件与 Sidecar 原子配对及统一 `"absent"` 哨兵**：凡涉及 Sidecar 元数据修改的操作（`csv_cell_formulas`、`csv_transform` 等），`base_hashes` 与 `commit.journal` 的 `PREPARE/COMMIT` 文件清单必须将 **`(数据文件, 配对 .meta.json)`** 一并纳入校验与重命名；对**所有新建目标文件**（含 `file_create` `overwrite=false`、`blob_output` 新路径及尚不存在的 `.meta.json`）统一记录 `base_hashes[path] = "absent"`，若 `pending` 期间外部新建了同名文件，`Accept` 复核即拒绝静默覆盖（防 TOCTOU）。

### 1.3 审阅采纳粒度（Accepted）
- **默认整单 Accept（崩溃可恢复）**：多文件替换在文件系统上不存在真正的原子性，因此采用**提交日志四阶段协议**（详见 [ADR-0006](../adr.md#adr-0006)）：
  1. `PREPARE`：锁外预计算快照压缩（含配对 `.meta.json` `meta_blake3`）与同目录临时文件 `fsync` → 持工作区写锁复核全部 `base_hashes`（含配对 Sidecar）→ `commit.journal` 记录 `prepared` 与文件清单；
  2. `COMMIT`：逐个 `rename` 并追加 `renamed <path>`；
  3. `FINALIZE`：刷新本地 `cache/state/` 指纹与公式依赖索引，状态置 `accepted`，日志写 `done`；
  4. `RECOVERY`：任何进程打开工作区时检查未完成日志——PREPARE 阶段回滚为 `pending`，COMMIT 阶段前滚完成，并输出恢复报告。
  对外语义仍是“要么全部生效、要么全部不生效”（崩溃后恢复完成即满足），保障 `CSV → MD → HTML` 因果一致；
- **显式剔除文件拆单**：桌面端与 CLI（`raben changeset split <id> --exclude <path>`）支持将某文件剔除并生成新的子 ChangeSet；若被剔除文件被下游 `blob_output.depends_on` 引用，或被单独剔除的是跨表级联重算的下游 CSV，必须弹出依赖过时警告（`W_FORMULA_DEPENDENT_STALE`；`--strict` 下报 `ERR_CHANGESET_DEPENDENT_STALE`）并允许用户选择一并剔除。

### 1.4 `stale` 冲突保护与恢复流（Accepted）
- 任一目标文件（或其配对 `.meta.json`）磁盘哈希与 `base_hashes` 不符时，**拒绝静默覆盖**并标红为 `stale`；
- **`.md` 非重叠章节一键 Rebase**：若外部改动仅影响该 `.md` 文件的其他 `section_id` 且目标章节原文哈希未变，提供 `raben changeset rebase <id>` 自动重放至最新基线并恢复为 `pending`；
- **`.csv` / `.html` / 重叠 `.md` 章节**：输出结构化冲突摘要（变更字段/章节/最新磁盘哈希），供 Agent 基于最新基线重新读取与提交。

---

## 2. 16 个 MCP Tools、2 个 Resources 与 3 个动态 Resource Templates（Phase 2.0 预留第 17 个多模态自检工具）

> 协议原则：**所有 MCP 工具名、参数名与错误码严格保持英文稳定不变**，以保障 Agent 确定性与最小 Token 开销；面向人类的桌面 UI 文案与 CLI 提示则随 11 语言配置切换。  
> **MCP 与 CLI `ToolRegistry` 同源机器自省**：`raben-core` 维护统一的 `ToolRegistry` 元数据注册表，既生成 `raben-mcp` 的 `tools/list`，又驱动 **`raben --schema [subcommand]`** 一次性导出 CLI 子命令参数 JSON Schema 及 27 个错误码 + 7 个警告码字典，使 Claude Code / Codex / Gemini CLI 等终端型 Agent 无需盲猜命令行参数即可实现零幻觉调用。

### 2.1 工具清单、参数与 Payload 截断上限

| 工具名 | 写权限 | 核心参数（`*` 为必填） | 返回摘要与硬性截断上限 |
|---|---|---|---|
| `workspace_list_files` | 只读 | `subpath?`, `extensions?`, `max_entries?=200` | 返回文件列表（相对路径/大小/mtime/类型，含已授权只读参考挂载点 `@<mount>/`），上限 `500` 条 |
| `workspace_search` | 只读 | `query*`, `scope?`, `max_hits?=20` | 全文与 CSV 列名命中片段 + 行号；硬上限 `50` 条 / `16KB` |
| `workspace_list_snapshots` | 只读 | `path?`, `limit?=20` | 快照 ID、原因、压缩大小、配对 `meta_blake3` 与时间戳；上限 `100` 条 |
| `workspace_propose_file` | 写入* | `path*`, `content*`, `overwrite?=false`, `changeset_id?`, `summary?` | 新建或整体替换业务文本文件（`.md` / `.csv` / `.html`；严禁触碰 `.git/**`、`.raben/**`、`.mcp.json` 等受保护控制路径，契约 01 §1.2）；返回 `changeset_id`, `op_id`, `diff_stat` |
| `md_get_outline` | 只读 | `path*`, `changeset_id?` | `section_id` 树、行范围、字数、估算 Token 与每节 **`section_sha`**（基于 `\r\n → \n` 归一化逻辑文本计算，跨平台确定性，契约 01 §2.5）；特殊节点 `@frontmatter`、`@preamble` |
| `md_read_section` | 只读 | `path*`, `section_id*`, `offset?=0`, `max_bytes?=32768`, `changeset_id?` | 章节原文 + `has_more`；单次硬上限 `64KB` |
| `md_propose_patch` | 写入* | `path*`, `section_id*`（含 `@frontmatter` / `@preamble`）, `mode*` (`replace\|insert_before\|insert_after\|delete`), `content?`, `expected_section_sha?`, `changeset_id?`, `summary?` | 返回 `changeset_id`, `op_id`, `status`, `diff_stat` 及受影响区域的 **`outline_delta`**（最新 `section_id` + `section_sha`，消除多步补丁额外往返）；`expected_section_sha` 不匹配时返回 `ERR_SECTION_CONFLICT` |
| `csv_profile` | 只读 | `path*`, `sample_rows?=5`, `changeset_id?` | 总行数、列类型、空值率、数值分位数、Sidecar 公式摘要、样本行（上限 `20` 行；遵循 `[privacy]` Zero-PII 策略：可全局省略样本行或按 `redact_columns` 掩码为 `"[REDACTED]"`，契约 01 §1.4） |
| `csv_query_sql` | 只读 | `path*`, `sql*`, `tables?`（`{别名: 路径}`）, `params?`（`{参数名: 标量字面量}`）, `limit?=100`, `changeset_id?` | **AST 白名单沙箱 + 类型化 `$param` 绑定**（见 §2.3，拦截无条件 `CROSS JOIN`）；默认 `100` 行，硬上限 `1,000` 行 / `64KB` 并返回 `truncated` |
| `csv_propose_transform` | 写入* | `path*`, `transform*` (`sql\|cell_formulas\|column_formula`), `output_path?`, `recalculate_volatile?=false`, `changeset_id?`, `summary?` | 返回 `changeset_id`, `op_id`, `preview_rows`（上限 `10`）及级联更新表列表；`recalculate_volatile=true` 时才推进 `TODAY()/NOW()`（契约 01 §6.7） |
| `office_convert` | 写入* | `input_path*`, `output_path*`, `sheet?`, `bom?=false`, `changeset_id?` | Phase 1: `.xlsx → .csv`；Phase 1.5: 含公式往返（自动隔离外链/DDE 公式，契约 01 §4.2）；Phase 2.1+: `.docx ↔ .md`；`review` 模式落 `blobs/` |
| `html_inspect_dom` | 只读 | `path*`, `selector?`, `max_depth?=4`, `changeset_id?` | 简化语义 DOM 树与 `data-raben-block` 摘要；硬上限深度 `6` / `400` 节点 |
| `html_propose_patch` | 写入* | `path*`, `target*` (`block_id\|css_selector`), `html*`, `changeset_id?`, `summary?` | 返回 `changeset_id`, `op_id`, `diff_stat` |
| `deck_build_and_export` | 写入* | `input_path*`, `output_path*`, `format*` (`html\|pdf`), `theme?`, `paper?`, `params?`, `reproducible?=false`, `changeset_id?` | 编译 `MD+CSV`（注入 `data-raben-cite` 血缘属性，支持 `$param` 参数绑定与可复现构建）或经沙箱导出 PDF；`review` 模式落 `blobs/` |
| `changeset_get_status` | 只读 | `changeset_id*` | 返回完整状态（`pending\|accepted\|rejected\|stale\|expired\|superseded`）、`rev`、冲突详情、失效 blob 列表与 `operations[]` 摘要 |
| `changeset_discard` | 写入* | `changeset_id*`, `reason?` | Agent 撤回**自己创建**的 `pending` ChangeSet（`actor` 校验仅防误操作，非安全边界）；Accept 永远只属于人类 |

> **Phase 2.0 多模态视觉自检预留**：预留只读工具 `deck_render_preview(path*, page?=1, max_width?=960, changeset_id?)`，由 Typst（Doc/Sheet）或隔离无头 WebView（Deck，先过 §1.6 净化）将指定页渲染为低分辨率 PNG（MCP `image` 内容块，单次 `≤ 256 KB`），供多模态 Agent 自我检查幻灯片文字溢出或排版拥挤并在提请人类审阅前自动修复。

- **MCP Resources、动态资源模板与 `roots` 只读挂载**：
  - 静态资源：`raben://workspace/tree`（紧凑目录树 JSON）、`raben://changesets/pending`（当前待审变更单摘要列表；支持 `resources/subscribe`，状态变化时推送 `notifications/resources/updated`）；
  - **3 个动态 Resource Templates（RFC 6570）**：
    1. `raben://doc/{+path}/outline`（Markdown 章节大纲，支持 `@` 零 Tool Call 挂载）；
    2. `raben://sheet/{+path}/profile`（CSV 列画像与公式摘要，支持 `@` 零 Tool Call 挂载，严格受 `[privacy]` Zero-PII 策略约束）；
    3. `raben://changeset/{id}/preview/{op_id}`（`mimeType: "text/html"`，v1.0 新增：面向支持 MCP Apps / Rich UI 的宿主暴露暂存 HTML `blob_output` 即时预览——**即使原暂存产物使用 `--allow-scripts` 构建，该端点亦无条件强制执行契约 03 §1.6 脚本剥离并注入 `default-src 'none'` 严格 CSP**，确保宿主聊天窗口内嵌渲染零脚本执行风险）；
  - **`roots/list` 只读参考挂载预留**：当宿主传入多根目录时，主目录作为可审阅工作区，其余根目录经系统与凭据敏感目录黑名单过滤后映射为只读参考挂载点 `@root_<n>/`（契约 01 §1.3）。
- **HTTP 传输安全（见 [ADR-0010](../adr.md#adr-0010)）**：启用 `--http` 时：
  1. 仅绑定 `127.0.0.1` / `::1`；
  2. 校验非空 `Authorization: Bearer <token>`（每次启动随机 32 字节）；
  3. **校验 `Origin`**：缺失或不在允许列表（默认空）时返回 `403`，防止 DNS rebinding；
  4. 校验 `Host` 头为 `127.0.0.1:<port>` / `localhost:<port>`。

### 2.1.1 工具元数据、进度与取消协议（对齐 MCP 规范演进）
- **目标协议版本**：完整功能要求 MCP 规范修订版 **`2025-06-18` 或更新**（`outputSchema` / `structuredContent` / elicitation 均自该版本引入）。初始化时按规范协商：客户端请求的版本若受支持则原样采用，否则回复服务端支持的最新版本；与 `2025-03-26` 客户端协商时降级为“仅文本结果 + 无 elicitation”（`auto` 模式下的破坏性操作改为直接拒绝并提示切换到 `review` 模式）。支持的版本列表写入 `raben mcp --version` 输出与 MCP Registry 清单，并纳入 MCP 契约测试矩阵。
- 全部工具声明 **tool annotations**：只读工具 `readOnlyHint: true`；写入工具 `readOnlyHint: false`、`destructiveHint: false`（`review` 模式下只暂存）；`auto` 模式下注册的写入工具 `destructiveHint: true`；所有工具 `openWorldHint: false`。
- 全部工具声明 **`outputSchema`** 并返回 `structuredContent`（同时保留文本摘要以兼容旧客户端）。
- **异步进度与取消**：耗时操作（百万行 `csv_profile` / `csv_query_sql`、`office_convert`、`deck_build_and_export`）支持 MCP `notifications/progress` 与 `notifications/cancelled`，响应宿主中止信号并及时释放计算线程。
- 宿主支持 **elicitation** 时，`auto` 模式（须先通过契约 01 §1.2 Workspace Trust 强校验）下的 `file_delete` 以及覆盖超过 1 MB 文件的操作，先通过 `elicitation/create` 请求用户确认。

### 2.3 `csv_query_sql` AST 白名单沙箱与类型安全 `$param` 绑定
- 以 `sqlparser` 解析，仅允许**单条** `Query`（`SELECT` / `WITH` / `UNION [ALL]`）；
- `FROM` / `JOIN` 只能引用已注册表名：`self`（= `path`）及 `tables` 参数中声明的别名（含只读挂载点 `@<mount>/...`）；每个路径都先经工作区沙箱（`canonicalize` + 根前缀 + 符号链接检查）解析，SQL 引擎本身**永不接触路径字符串**；
- **类型安全参数占位符**：允许 AST 中出现标量参数占位符（`$name` 或 `:name`），仅由内核在 AST 层绑定为经过类型校验的标量字面量（字符串 / 数值 / 布尔 / ISO 日期，绝不允许拼接标识符或 SQL 片段），为参数化 `raben-view` 与 Phase 2.1+ Pro 批量区域交付提供零注入基础；
- **禁止**：任何表函数（`read_csv`、`read_parquet`、`read_json`、`read_ipc`、`read_ndjson` 等）、以字符串字面量作为表名、`COPY` / `ATTACH` / `INSTALL` / `LOAD` / `SET` / `PRAGMA` / `CREATE` / `INSERT` / `UPDATE` / `DELETE` / `DROP`；
- **防笛卡尔积 OOM 护栏**：AST 层默认拒绝无 `ON` / `USING` 条件的 `CROSS JOIN` 与隐式逗号多表笛卡尔积（除非两表行数乘积 ≤ `1,000,000`），并启用 Polars Streaming 内存上限，防止同步 Rayon 线程触发进程 OOM；
- 违规返回 `ERR_SQL_FORBIDDEN_CONSTRUCT`，`details.node` 标明被拒绝的 AST 节点类型；
- 同一沙箱同样适用于 `raben-view` 代码块与 Sidecar `charts[].sql`。

### 2.2 统一错误响应信封

```json
{
  "ok": false,
  "error": {
    "code": "ERR_CHANGESET_STALE",
    "message": "Target file report.md was modified externally since changeset cs_01JFK9V2 was created.",
    "retryable": false,
    "details": {
      "changeset_id": "cs_01JFK9V2",
      "path": "report.md",
      "expected_sha256": "sha256:9f2c41a8...",
      "actual_sha256": "sha256:7d11a0c2...",
      "rebase_available": true
    }
  }
}
```

---

## 3. 稳定机器错误码表（27 个错误码 + 7 个警告码）

| 错误码（稳定英文） | 触发场景 | 可重试 | 桌面端 i18n Key |
|---|---|---|---|
| `ERR_PATH_ESCAPE` | `../`、符号链接逃逸出工作区根目录，或试图写入/删除工作区内受保护控制路径（`.git/**`、`.raben/**`、`.mcp.json`、`.cursor/**`、`.github/**` 等，契约 01 §1.2） | 否 | `err.path_escape` |
| `ERR_FILE_NOT_FOUND` | 目标文件不存在 | 否 | `err.file_not_found` |
| `ERR_FILE_TOO_LARGE` | 单次读取/构建超出内存保护阈值 | 否 | `err.file_too_large` |
| `ERR_WRITE_MODE_READONLY` | `readonly` 模式下调用写入工具，或试图修改只读参考挂载点 `@<mount>/` | 否 | `err.readonly` |
| `ERR_SECTION_NOT_FOUND` | 指定的 Markdown `section_id` 未命中 | 否 | `err.section_not_found` |
| `ERR_SQL_READONLY_VIOLATION` | `csv_query_sql` 含非 `SELECT`/`WITH` 语句 | 否 | `err.sql_readonly` |
| `ERR_SQL_TIMEOUT` | Polars SQL 执行超过 `sql_timeout_ms` | 是 | `err.sql_timeout` |
| `ERR_SQL_SYNTAX` | SQL 语法或列名错误 | 否 | `err.sql_syntax` |
| `ERR_FORMULA_CYCLE` | A1 公式依赖图存在循环引用（含跨文件循环引用） | 否 | `err.formula_cycle` |
| `ERR_FORMULA_SYNTAX` | 公式语法错误或未知函数 | 否 | `err.formula_syntax` |
| `ERR_CHANGESET_NOT_FOUND` | 找不到指定 `changeset_id` | 否 | `err.changeset_not_found` |
| `ERR_CHANGESET_STALE` | 磁盘基线（含配对 Sidecar）哈希不匹配，禁止静默覆盖 | 否 | `err.changeset_stale` |
| `ERR_CHANGESET_NOT_PENDING` | 对已终态的 ChangeSet 执行追加/接受 | 否 | `err.changeset_not_pending` |
| `ERR_IPC_UNAUTHORIZED` | 本地 IPC 首帧令牌校验失败 | 否 | `err.ipc_unauthorized` |
| `ERR_PDF_BROWSER_NOT_FOUND` | CLI 无头导出 Deck PDF 未探测到可用浏览器 | 否 | `err.pdf_browser_missing` |
| `ERR_ENCODING_DECODE_FAILED` | CSV 无法通过 BOM/UTF-8/Locale 回退解码 | 否 | `err.encoding_decode` |
| `ERR_SQL_FORBIDDEN_CONSTRUCT` | SQL 含表函数、无保护 `CROSS JOIN`、未注册表名或非只读语句 | 否 | `err.sql_forbidden` |
| `ERR_SECTION_CONFLICT` | `expected_section_sha` 与当前章节哈希不符 | 否 | `err.section_conflict` |
| `ERR_FILE_EXISTS` | `workspace_propose_file` 目标已存在且未声明 `overwrite` | 否 | `err.file_exists` |
| `ERR_WORKSPACE_LOCKED` | 等待工作区写锁超时 | 是 | `err.workspace_locked` |
| `ERR_CHANGESET_REV_CONFLICT` | ChangeSet 并发追加导致 `rev` 不一致 | 是 | `err.changeset_rev_conflict` |
| `ERR_CHANGESET_BLOB_INVALIDATED` | 存在已失效的暂存产物，需重新生成或剔除 | 否 | `err.changeset_blob_invalidated` |
| `ERR_CHANGESET_ACTOR_MISMATCH` | `changeset_discard` 试图撤回非本 Agent 创建的 ChangeSet | 否 | `err.changeset_actor_mismatch` |
| `ERR_HTTP_ORIGIN_FORBIDDEN` | HTTP 传输 `Origin` / `Host` 校验失败 | 否 | `err.http_origin` |
| `ERR_MERMAID_RENDERER_UNAVAILABLE` | `--strict` 下导出含 Mermaid 的 PDF，但 CLI 环境没有可用渲染器 | 否 | `err.mermaid_renderer` |
| `ERR_CHANGESET_DEPENDENT_STALE` | `--strict` 下拆单剔除了上游变更所依赖的跨表公式下游 CSV，或导出含超白名单原始 HTML | 否 | `err.changeset_dependent_stale` |
| `ERR_TYPST_SANDBOX_VIOLATION` | Typst 排版触及工作区外路径或触发页数/超时护栏（契约 03 §1.4.1） | 否 | `err.typst_sandbox` |

> **警告码（不中断执行，随结果返回 `warnings[]`）**：`W_ACTIVE_CONTENT`（写入内容含脚本 / 事件属性 / 外部工作簿公式等主动内容，见 §6 与契约 01 §4.2）、`W_MERMAID_NOT_RENDERED`（PDF 中 Mermaid 以占位框输出）、`W_FORMULA_FALLBACK_SVG`（公式无法转换为 Typst math，已改用 KaTeX 预渲染 SVG）、`W_FORMULA_DEPENDENT_STALE`（拆单剔除了跨表级联重算的下游 CSV，落盘后下游表将暂留旧值）、`W_RAW_HTML_DEGRADED`（Markdown 内含超白名单的原始 HTML 块，Typst PDF 已降级为纯文本/提示框输出）、`W_UNTRUSTED_AUTO_POLICY_DOWNGRADED`（`workspace.toml` 或 `raben mcp --write-mode auto` 请求自动落盘，但工作区未获本机信任，已强制降级为 `review`）、`W_UNTRUSTED_MOUNT_IGNORED`（可提交 `workspace.toml` `[mounts]` 指向工作区外路径但未获本机 `trusted_workspaces.json` 显式挂载授权，已自动忽略该外部挂载点）。

---

## 4. 本地 `raben-ipc` 协议与安全规范

### 4.1 端点命名与权限（TOCTOU 与符号链接防护）
- **Linux**：`$XDG_RUNTIME_DIR/raben/<ws_hash12>.sock`（未设置 `XDG_RUNTIME_DIR` 时回退至 `~/.cache/raben/run/`，目录权限 `0700`），socket 权限 `0600`；
- **macOS**：`~/Library/Caches/dev.rabenfolio/run/rf-<ws_hash12>.sock`（若路径超出 `sun_path` 104 字节上限则回退 `$TMPDIR/raben-<uid>/rf-<ws_hash12>.sock`，父目录须为 `0700` 且校验 `st_uid == geteuid()`、拒绝符号链接），socket 权限 `0600`；
- **Windows**：`\\.\pipe\raben-<sid>-<ws_hash12>`，应用仅允许当前用户 SID 访问的 DACL；
- `<ws_hash12>` 为工作区规范化绝对路径的 SHA-256 前 12 位十六进制字符。
- **防符号链接抢占**：Unix 平台创建运行时目录与 `.json` 会话文件时，强制校验父目录非符号链接且归属当前 `euid`，写入会话文件采用 `O_CREAT | O_EXCL | O_NOFOLLOW` 临时文件 + 原子 `rename`，杜绝共享临时目录中的 TOCTOU / symlink 攻击。

### 4.2 运行时文件（移出工作区）格式与崩溃清理
> 运行时会话与鉴权令牌严格存放于**用户私有运行时目录**，工作区内绝不写入任何令牌，杜绝 Git / Dropbox / iCloud 同步泄露（[ADR-0010](../adr.md#adr-0010)）：
> - Linux：`$XDG_RUNTIME_DIR/raben/<ws_hash12>.json`（回退 `~/.cache/raben/run/`）
> - macOS：`~/Library/Caches/dev.rabenfolio/run/<ws_hash12>.json`
> - Windows：`%LOCALAPPDATA%\RabenFolio\run\<ws_hash12>.json`
>
> 文件权限 `0600` / 仅当前用户 SID 的 DACL。客户端按工作区规范化路径计算 `<ws_hash12>` 即可定位，无需在工作区放置指针。

```json
{
  "protocol_version": 1,
  "pid": 48219,
  "started_at": "2026-12-25T10:00:00Z",
  "workspace": "/home/lin/finance-q4",
  "endpoint": "/run/user/1000/raben/a91c4e02f31b.sock",
  "auth_token": "rk_live_placeholder_32_byte_random_hex"
}
```
- 新进程连接前先检测 `pid` 是否存活并发送 `ping`；若连接被拒或 `pid` 已退出，安全清理过期运行时文件并回退为无 GUI 持久化模式（变更直接落盘至 `.raben/changesets/`）。

### 4.3 NDJSON 帧格式与事件枚举
- 每条消息为单行 UTF-8 JSON + `\n`；
- **强制首帧鉴权**：连接建立后 1 秒内客户端必须发送 `{"type":"auth","token":"...","protocol_version":1}`，校验失败立即返回 `ERR_IPC_UNAUTHORIZED` 并断开；
- **服务端推送事件类型**：
  - `changeset.created`（新建 ChangeSet，携带 `changeset_id`, `summary`, `op_count`）
  - `changeset.updated`（追加操作至现有 ChangeSet）
  - `changeset.resolved`（状态变更为 `accepted` / `rejected` / `stale` / `expired` / `superseded`，携带 `rev` 与 `resolved_by`）
  - `changeset.recovered`（启动时提交日志恢复完成，携带 `changeset_id` 与 `action: rolled_back|rolled_forward`）
  - `file.external_changed`（工作区文件被外部程序改动，携带 `path`, `sha256`）
  - `workspace.focus_file`（CLI `raben open <file>` 通知已打开桌面端切换至对应标签页）

---

## 5. 工作区并发锁

> 详见 [ADR-0006](../adr.md#adr-0006)。

| 资源 | 机制 | 持锁方 |
|---|---|---|
| 工作区写锁 `.raben/locks/workspace.lock` | OS 建议锁（`fd-lock`；Windows `LockFileEx`），等待超时默认 `3000 ms` → `ERR_WORKSPACE_LOCKED` | Accept / Reject / split / rebase、快照 GC、`meta relink`、Sidecar 写入 |
| ChangeSet 追加 | 乐观并发：读 `rev` → 写临时文件 → 持写锁比较 `rev` → `rename` | 所有写入类 MCP 工具与 CLI `--stage` |
| `snapshots/manifest.jsonl` | 持写锁 + `O_APPEND` 单次写入完整行；读取端容忍末行截断 | 快照引擎 |
| 只读工具 | 不加锁，读取一致快照（先读 ChangeSet `rev`，结束时复核） | — |

- **缩短持锁时间**：Accept 的耗时步骤（大文件快照压缩、新内容写临时文件并 `fsync`）在**锁外**预先完成，并记录各目标文件（及配对 Sidecar）的 `base_sha256`；随后才获取写锁，在锁内只做“复核哈希 → 写 `prepared` 日志 → 逐个 `rename` → 写 `done`”。复核失败则丢弃预计算结果、标记 `stale`。这样即使是 GB 级 CSV，持锁时间也只有毫秒到百毫秒级，不会让并发的 ChangeSet 追加因 3 s 超时而报 `ERR_WORKSPACE_LOCKED`。
- **超时按操作分级**：交互类写入用 `lock_timeout_ms`（默认 3 s）；Accept / Reject / 快照 GC 用 `maintenance_lock_timeout_ms`（默认 30 s），等待期间桌面端显示进度。

- 检测到工作区位于网络文件系统（SMB / NFS / 部分云盘挂载）时，建议锁不可靠：桌面端顶部提示“并发保护已降级”，CLI 输出 `warn`。

## 6. 审阅可见性、大表结构化 Diff 与提示词注入防护

- Diff 审阅视图（桌面端与 `raben changeset show`）必须高亮：零宽字符与双向控制符（`U+200B–U+200F`、`U+202A–U+202E`、`U+2066–U+2069`）、新增 `<script>` / `<iframe>` / `on*=` 事件属性、外链 URL；
- **大表结构化 Diff 视图**：当单张 CSV 变更超过 `1,000` 行或文件大于 `2 MiB` 时，桌面端与 CLI 禁止展开全量逐行文本 Diff，自动切换为结构化摘要：**① 列 Schema 增删改与类型变化；② 配对 Sidecar 公式与格式 Diff；③ 数值列关键聚合变化（行数 / `SUM` / `AVG` / 空值率 Δ）；④ 虚拟化前 `N` 条差异样本行（默认 100 行，可分页翻看）**；
- `blob_output` 审阅必须展示 `provenance` 溯源链和“源码视图”，不能只给渲染预览；
- Accept 按钮旁显示“本次变更涉及的文件数 / 新增外链数 / 新增脚本数”摘要。
- **主动内容告警**：`html_propose_patch`、`workspace_propose_file` 写入的内容若含 `<script>`、`<iframe>`、`<object>`、`<embed>`、`on*=` 事件属性或 `javascript:` URL，工具结果附带警告 `W_ACTIVE_CONTENT`（不阻止暂存），并在审阅视图中置顶显示；这些内容在导出时默认会被净化（契约 03 §1.6）。
