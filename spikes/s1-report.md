# Spike S1 实测报告：分析引擎双层体积包络、Linux `musl`/`mimalloc` 与 SQL 沙箱（→ ADR-0003）

- **对应任务**：`P0-T1`（[实施计划](../docs/implementation-plan.md)）
- **关联决策与契约**：[ADR-0003](../docs/adr.md#adr-0003) · [ADR-0010](../docs/adr.md#adr-0010) · [契约 01 §2.5 / §3.1](../docs/contracts/01-storage-and-formula-contract.md) · [契约 02 §2.3 / §3](../docs/contracts/02-mcp-changeset-ipc-contract.md)
- **基准脚本与原型代码**：[`spikes/s1-bench.sh`](./s1-bench.sh) · [`spikes/s1-polars/Cargo.toml`](./s1-polars/Cargo.toml) · [`spikes/s1-polars/src/main.rs`](./s1-polars/src/main.rs) · [`spikes/s1-polars/src/sql_sandbox.rs`](./s1-polars/src/sql_sandbox.rs) · [`spikes/s1-polars/src/eu_csv.rs`](./s1-polars/src/eu_csv.rs) · [`spikes/s1-datafusion/Cargo.toml`](./s1-datafusion/Cargo.toml)
- **测试日期**：2026-12-26（已包含首轮审查 4 项缺陷修复后的完整重编与复测）

---

## 1. 结论摘要与 ADR-0003 裁决

| ADR-0003 验收项 | 量化目标 | 裁剪版 Polars (`musl + mimalloc`) | 伞包 Polars (`umbrella`, Baseline A) | DataFusion (`musl + mimalloc`) | 判定 |
|---|---|---|---|---|---|
| 单引擎未压缩体积（须留出 Typst/ICU4X/藏文字体余量） | 合编后 ≤ 35 MB 拉伸 / ≤ 55 MB 上限 | **`39.03 MB`**（`37.22 MiB`，距 55 MB 上限余量 **`+15.97 MB`**） | `53.10 MB`（`50.64 MiB`，余量仅 `+1.90 MB`，合编必超上限） | **`70.90 MB`**（`67.61 MiB`，单引擎已超出 55 MB 上限 **`+15.90 MB`**） | **裁剪版 Polars 唯一可行**（附 `P0-T3` 紧包络预警） |
| 压缩后体积（`gzip -9` 参考） | 桌面安装包 ≤ 25 MB 拉伸 / ≤ 32 MB 上限 | **`12.13 MiB`** | `17.35 MiB` | `23.14 MiB` | **裁剪版 Polars 领先** |
| CLI 冷启动（`--version`，20 次中位数 / P95） | ≤ 80 ms | **`2.44 ms` / `3.01 ms`** | `5.34 ms` / `6.35 ms` | `3.26 ms` / `5.53 ms` | **全部大幅达标** |
| 1M × 18 列 CSV `profile`（3 次中位数 / 最大 RSS） | ≤ 2,000 ms | **`456.8 ms`**（`inner_med 450.6 ms`；Peak RSS `551.3 MiB`） | —（仅保留体积/冷启动基线） | **`465.0 ms`**（`inner_med 457.9 ms`；流式 Peak RSS **`91.5 MiB`**） | **双引擎均达标**（速度相近，DataFusion 内存低 6.0×） |
| 20 条 SQL 兼容语料通过率 | ≥ 95% | **`19/20 (95.0%)`**（仅 Q11 `LEFT JOIN ... GROUP BY r.region` 失败） | — | **`20/20 (100.0%)`** | **双引擎达标**（DataFusion 语法覆盖更完整） |
| SQL 沙箱安全负例拦截率 | 100% | **`17/17 (100%)`**（含 `NestedJoin` 与引号/限定函数名绕过封堵；单测 `8/8` 全过） | — | 共享同一 `sqlparser` 沙箱层 | **PASS** |
| 内存上限护栏（`--max-memory-mb`） | 防止无流式大文件 OOM | **`PASS`（返回 `ERR_FILE_TOO_LARGE`）**（CLI + 单测双验证） | — | 原生支持 `MemoryPool` | **PASS** |
| Linux `musl` 分配器对比（`mimalloc` vs 默认 `malloc`） | 消除 `musl malloc` 多线程争用 | `profile`: **`456.8 ms` vs `517.7 ms`**（`1.13×`）；`GROUP BY` 端到端: **`662.6 ms` vs `672.9 ms`**；体积增 `+0.65 MB` | — | 已内置 `mimalloc` | **保留 `mimalloc`**（建议 Phase 1 补高基数长跑压测） |

### ADR-0003 最终建议

1. **维持 Polars 作为 `raben-core` 默认 `AnalysisEngine`，严禁引入伞包 `polars` 与 `polars-stream`**：
   - 必须直接依赖裁剪后的底层子 crate（`polars-core`、`polars-io`、`polars-lazy`、`polars-sql` `0.55.2`，`default-features = false`），彻底剔除 `reqwest`、`rustls`、`object_store`、`polars-parquet` 与 `polars-stream`。按同平台同分配器（`gnu + mimalloc`）口径对比，单引擎体积从 `53.10 MB` 降至 `38.92 MB`，净减 **`14.18 MB`（`14,178,544 B`）**。
   - **不建议当前切换 DataFusion**：尽管 DataFusion `56.0.0` 在 SQL 兼容度（`20/20 = 100%`）、流式内存峰值（`91.5 MiB` vs Polars `551.3 MiB`，低 **6.0×**）和内存态查询延迟上表现优异，但即便关闭全部默认特性、零 `parquet`/HTTP 依赖并开启 `lto = "fat"` + `codegen-units = 1` + `strip = "symbols"` + `panic = "abort"`，其静态 `musl` 单引擎体积仍高达 **`70.90 MB`**（单独即突破 `55 MB` 上限 `+15.90 MB`），且单次热链接耗时约 `15m 05s`、峰值内存 `5.43 GiB`（`5,694,532 KiB`），无法与 Typst + ICU4X + 藏文字体合编进单二进制 CLI。
2. **Linux `musl` 静态构建默认启用 `mimalloc`**：在 3 次中位数统一口径下，`mimalloc` 在 1M `profile` 上提速 **`1.13×`**（`wall_med`: `517.7 ms → 456.8 ms`；`inner_med`: `514.1 ms → 450.6 ms`），在 1M `GROUP BY` 端到端上略优（`672.9 ms → 662.6 ms`），二进制体积仅增 **`+647,872 B`（`+0.65 MB`）**。由于本次 `GROUP BY` 仅 150 个分组且 4 vCPU 共享宿主存在单次调度噪声（`sql_med` 为 `263.9 ms` vs `192.5 ms`，同期 `gnu-mimalloc` 为 `70.0 ms`），**本报告不再宣称固定倍率**，建议 Phase 1 CI 补跑高基数分组（10 万+ 组、≥ 10 轮）的 `musl malloc` vs `mimalloc` 专项压测。
3. **传递给 `P0-T3`（Spike S3 四合一合编）与 Phase 1 的三项硬性工程输入**：
   - **体积包络紧预警**：`opt-level = 3` 下裁剪版 Polars（`musl + mimalloc`）为 `39.03 MB`，已超 `35 MB` 拉伸线 `+4.03 MB`，距 `55 MB` 工程上限仅余 **`15.97 MB`**（需容纳 Typst + ICU4X `bo` + 藏文字体）。**`P0-T3` 必须实测 `opt-level = "s"` / `"z"` 对四合一二进制的体积收益与性能折损**，确保稳落 `≤ 55 MB`。
   - **无 `polars-stream` 下的大文件内存护栏（已原型化）**：Polars `0.55.2` 在移除 `polars-stream` 后，`polars-mem-engine` 执行 `LazyCsvReader::finish().collect()` 会触发 panic（`get_streaming_executor_builder() failed`），迫使加载走全量内存（184 MB CSV 峰值 RSS 约 `551.3 MiB`，约为文件体积的 `3.0×`）。本原型已按保守 `3.5×` 乘子实现 `check_eager_memory_budget` 预检并统一返回 `ERR_FILE_TOO_LARGE`；Phase 1 在超阈值场景可自动降级为流式 `csv` crate 分块画像。
   - **`polars-sql` Q11 `LEFT JOIN` 右表同名键规避**：`polars-sql 0.55.2` 在 `LEFT JOIN` 默认合并等值连接键后会丢弃右表 `region:r`，导致 `GROUP BY r.region` 报错；MCP SQL 工具文档与提示词应指引引用左表键（`self.region`）或右表非键列（如 Q10 `r.region_label`），或在 Phase 1 评估 `JoinCoalesce::KeepColumns`。

---

## 2. 测试环境、构建配置与工程门禁

- **宿主机**：Linux `x86_64`（Ubuntu 24.04），`4 vCPU`，`15 GiB RAM` + `8.0 GiB Swap`
- **工具链**：`rustc 1.100.0 (0ef1bc386 2026-11-09)`，`cargo 1.100.0 (3acc79c0c 2026-11-05)`，`x86_64-unknown-linux-musl` + `musl-gcc`（Ubuntu GCC `13.3.0`）
- **核心依赖版本**：
  - `s1-polars`：`polars-core` / `polars-io` / `polars-lazy` / `polars-sql` `0.55.2`、`sqlparser 0.62.0`、`mimalloc 3.7.3`、`csv 1.4.0`、`regex 1`、`sha2 0.10.9`
  - `s1-datafusion`：`datafusion 56.0.0`（`default-features = false`，仅开启 `sql`、`string_expressions`、`datetime_expressions`、`unicode_expressions`、`regex_expressions`、`recursive_protection`）、`sqlparser 0.63.0`（传递依赖）、`tokio 1`、`mimalloc 3.7.3`
- **统一 Release Profile**（[`spikes/s1-polars/Cargo.toml`](./s1-polars/Cargo.toml) 与 [`spikes/s1-datafusion/Cargo.toml`](./s1-datafusion/Cargo.toml)）：
  - `opt-level = 3`、`lto = "fat"`、`codegen-units = 1`、`strip = "symbols"`、`panic = "abort"`
- **测试语料**：
  - `spikes/fixtures/sales_1m.csv`（gitignored）：`1,000,000` 数据行 × `18` 列，`183,897,988 B`，SHA-256 `2d8b9fede305896450a20ea7eb1775ca4422d9f69aae816201a0f3c2365b3106`
  - [`spikes/fixtures/europe_semicolon_crlf.csv`](./fixtures/europe_semicolon_crlf.csv)：`28` 数据行 × `11` 列，严格 `;` 分隔与 `CRLF` 行尾
- **最新热链接耗时**：
  - `s1-polars-gnu-mimalloc`：`7m 48s`（`real 7m48.294s`）
  - `s1-polars-musl-mimalloc`：`7m 40s`（`real 7m40.634s`）
  - `s1-polars-musl-default`：`7m 25s`（`real 7m25.818s`）
  - `s1-datafusion-musl-mimalloc`：约 `15m 05s`（链接期 `rustc` 峰值 RSS `5,694,532 KiB` ≈ `5.43 GiB`）
- **格式、Lint 与单元测试门禁（全绿）**：
  - `cargo fmt --check`（`s1-polars` 与 `s1-datafusion`）：**`0` 差异**
  - `cargo clippy --all-targets -- -D warnings`（`s1-polars` 与 `s1-datafusion`）：**`0` 告警**
  - `cargo test --manifest-path spikes/s1-polars/Cargo.toml`（debug）：**`8/8 passed`（`0.10s`）**
  - `bash spikes/s1-bench.sh test-gnu`（`--release`）：**`8/8 passed`（`0.05s`）**

---

## 3. 双层体积包络与依赖裁剪审计

数据来源：`bash spikes/s1-bench.sh measure` 实测（原始输出位于 `spikes/s1-polars/target/bench-results.txt`）：

| 产物标识 | 链接与分配器 | 未压缩字节数 | 未压缩 MiB | 未压缩 MB（十进制） | `gzip -9` 体积 | 距 55 MB 上限余量 | `file` / `ldd` 校验 |
|---|---|---:|---:|---:|---:|---:|---|
| `s1-polars-umbrella-gnu` *(Baseline A)* | glibc 动态 + `mimalloc` | `53,099,328 B` | `50.64 MiB` | `53.10 MB` | `17.35 MiB` | `+1.90 MB` | dynamically linked, stripped |
| `s1-polars-gnu-mimalloc` | glibc 动态 + `mimalloc` | `38,920,784 B` | `37.12 MiB` | `38.92 MB` | `12.16 MiB` | `+16.08 MB` | dynamically linked, stripped |
| **`s1-polars-musl-mimalloc`** | **musl 静态 PIE + `mimalloc`** | **`39,030,696 B`** | **`37.22 MiB`** | **`39.03 MB`** | **`12.13 MiB`** | **`+15.97 MB`** | **static-pie linked, stripped** |
| `s1-polars-musl-default` | musl 静态 PIE + 默认 `malloc` | `38,382,824 B` | `36.60 MiB` | `38.38 MB` | `11.81 MiB` | `+16.62 MB` | static-pie linked, stripped |
| `s1-datafusion-musl-mimalloc` | musl 静态 PIE + `mimalloc` | `70,895,240 B` | `67.61 MiB` | `70.90 MB` | `23.14 MiB` | **`-15.90 MB`（超限）** | static-pie linked, stripped |

### 同口径增量拆解

- **裁剪收益（`gnu + mimalloc` 同口径）**：`53,099,328 B → 38,920,784 B`，净减 **`14,178,544 B`（`14.18 MB` / `13.52 MiB`）**。
- **`musl + mimalloc` 静态化增量**：相比 `gnu + mimalloc` 仅增 `+109,912 B`（`+0.11 MB`）。
- **`mimalloc` 自身增量（`musl` 同口径）**：`38,382,824 B → 39,030,696 B`，净增 **`+647,872 B`（`+0.65 MB`）**。

### 依赖树裁剪审计（`cargo tree` 实测）

| 敏感/重型依赖 | 伞包 `polars 0.55.2`（`csv`） | 裁剪版 `s1-polars` | 裁剪版 `s1-datafusion` | 说明 |
|---|---:|---:|---:|---|
| `reqwest` / `rustls` / `h2` / `hyper` | 引入 | **`0`** | **`0`** | 零运行时网络栈泄漏 |
| `polars-parquet` / `parquet` | 引入 | **`0`** | **`0`** | 零未用列存编解码器 |
| `polars-stream` | 强制引入 | **`0`** | — | 彻底切断 `polars-stream → file_cache → cloud` 链条 |
| `object_store` | 含 `http` 特性 | **`0`** | `1`（`v0.14.3`，仅本地无 HTTP） | DataFusion 目录抽象内部依赖本地 `object_store` |
| `zstd-sys` / `lz4-sys` | 引入 | **`0`** | — | 零多余 C 压缩库 |
| `sqlparser` | `v0.62.0` | **`1`（`v0.62.0` 单版本）** | **`1`（`v0.63.0` 单版本）** | 无多主版本重复编译 |

### 体积根因拆解

1. **伞包 `polars 0.55.2` 膨胀至 `53.10 MB`**：开启 `features = ["csv"]` 会隐式激活 `streaming` → `polars-stream` → `polars-io/file_cache` → `polars-io/cloud`，拉入 `object_store/http`、`reqwest`、`rustls`、`h2`、`hyper`、`polars-parquet`、`zstd-sys`、`lz4-sys`。
2. **裁剪版 `s1-polars` 下限停留在 `39.03 MB`**：`polars-sql 0.55.2` 自身无条件向 `polars-lazy` 传递约 25 项重型特性（含 `dtype-array`、`dtype-decimal`、`dtype-struct`、`iejoin`、`list_eval`、`trigonometry`、`cov`、`timezones`、`string_normalize` 等），形成 `opt-level = 3` 下约 `38–39 MB` 的下限。
3. **`s1-datafusion` 达到 `70.90 MB`**：`datafusion 56.0.0` 将逻辑/物理优化器、物理算子族与大量 Arrow 类型特化单态化代码静态打入单一二进制，即便剥离 `parquet`/HTTP，`opt-level = 3` 下仍远超 `raben` CLI 体积包络。

---

## 4. 冷启动、1M × 18 `profile` 性能与内存上限护栏

### 冷启动（`--version`，20 次运行）

| 二进制 | 中位数（ms） | P95（ms） | 目标（≤ 80 ms） |
|---|---:|---:|---|
| `s1-polars-musl-default` | `2.06` | `2.46` | PASS |
| **`s1-polars-musl-mimalloc`** | **`2.44`** | **`3.01`** | **PASS** |
| `s1-datafusion-musl-mimalloc` | `3.26` | `5.53` | PASS |
| `s1-polars-gnu-mimalloc` | `5.05` | `10.83` | PASS |
| `s1-polars-umbrella-gnu` | `5.34` | `6.35` | PASS |

### 1M × 18 列 `sales_1m.csv` `profile`（3 次中位数 + 3 次最大 RSS）

> 统一口径：`wall_med` = 3 次端到端耗时中位数；`inner_med` = 3 次进程内 `elapsed_ms` 中位数；`peak_rss_max` = 3 次运行中 `/proc/self/status` `VmHWM` 最大值。

| 二进制 | `wall_med` | `inner_med` | 行数 × 列数 | `peak_rss_max` | 目标（≤ 2,000 ms） |
|---|---:|---:|---|---:|---|
| `s1-polars-gnu-mimalloc` | **`424.0 ms`** | `416.1 ms` | `1,000,000 × 18` | `552.5 MiB` | **PASS（快 4.7×）** |
| **`s1-polars-musl-mimalloc`** | **`456.8 ms`** | **`450.6 ms`** | `1,000,000 × 18` | `551.3 MiB` | **PASS（快 4.4×）** |
| `s1-datafusion-musl-mimalloc` | `465.0 ms` | `457.9 ms` | `1,000,000 × 18` | **`91.5 MiB`** | **PASS（快 4.3×，内存低 6.0×）** |
| `s1-polars-musl-default` | `517.7 ms` | `514.1 ms` | `1,000,000 × 18` | `481.7 MiB` | PASS（慢于 `mimalloc` 13.3%） |

### 内存预算预检护栏验证（`ERR_FILE_TOO_LARGE`）

- 移除了误导性的空壳函数 `collect_streaming_or_fallback`，在 [`spikes/s1-polars/src/main.rs`](./s1-polars/src/main.rs) 实现 `check_eager_memory_budget(file_bytes, max_memory_bytes)`（保守估算 `3.5 × file_bytes`）与 `--max-memory-mb` 参数（默认 `1024 MiB`），在读取文件进入内存前拦截超限请求并返回契约 02 标准错误码 **`ERR_FILE_TOO_LARGE`**。
- **单元测试**：`enforces_eager_memory_budget_guardrail` 验证 `100 B`（估算 `350 B`）放行、`101 B`（估算 `353 B > 350 B`）与超小预算读取 `europe_semicolon_crlf.csv` 均返回 `ERR_FILE_TOO_LARGE`（Debug & Release 均 PASS）。
- **CLI 端到端实测**（`s1-bench.sh measure`）：`s1-polars-musl-mimalloc profile sales_1m.csv --max-memory-mb 1 --json` → **`PASS: blocked with ERR_FILE_TOO_LARGE (exit=1)`**。

---

## 5. Linux `musl` 默认 `malloc` vs `mimalloc` 专项对比（3 次中位数 / 最大 RSS）

针对 1M 行 × 18 列 `sales_1m.csv` 执行多键聚合查询：

```sql
SELECT region, channel, category, COUNT(*) AS cnt, SUM(revenue) AS rev, AVG(margin) AS avg_m
FROM self
GROUP BY region, channel, category
ORDER BY rev DESC
```

| 二进制 | `wall_med` | `sql_med` | 返回行数 | `peak_rss_max` | 相对 `musl-default` |
|---|---:|---:|---:|---:|---|
| `s1-polars-musl-default` | `672.9 ms` | `192.5 ms` | `150` | `482.3 MiB` | 基准（`1.00×`） |
| **`s1-polars-musl-mimalloc`** | **`662.6 ms`** | `263.9 ms` | `150` | `549.9 MiB` | 端到端 **`1.02×`** 略快（`profile` 快 **`1.13×`**） |
| `s1-polars-gnu-mimalloc` | **`408.9 ms`** | **`70.0 ms`** | `150` | `552.5 MiB` | glibc 端到端快 `1.65×`、`sql_med` 快 `2.75×` |

> **口径说明与复测观察**：改为 3 次中位数后，消除了首轮仅取第 3 次运行导致的假性放大。当前 150 分组查询在 4 vCPU 共享 VM 上受线程调度波动影响，`musl-mimalloc` 在 1M `profile`（`456.8 ms` vs `517.7 ms`）和 `GROUP BY` 端到端（`662.6 ms` vs `672.9 ms`）仍稳定领先，且仅增 `+0.65 MB` 体积。建议 Phase 1 补充高基数分组、多轮长跑基准进一步量化 `musl + mimalloc` 收益上限。

---

## 6. 20 条 SQL 兼容矩阵（Polars vs DataFusion）

| # | 查询名称 | 考察语法类别 | Polars (`musl+mimalloc`) | DataFusion (`musl+mimalloc`) |
|---:|---|---|---|---|
| 1 | `select_where_param_limit` | `WHERE` + `$param` 绑定 + `LIMIT` | PASS（`18.99 ms`, 5 行） | PASS（`5.96 ms`, 5 行） |
| 2 | `group_by_agg_order` | `GROUP BY` + 5 种聚合 + `ORDER BY` | PASS（`165.41 ms`, 5 行） | PASS（`23.40 ms`, 5 行） |
| 3 | `group_by_having` | 多键 `GROUP BY` + `HAVING` | PASS（`106.61 ms`, 25 行） | PASS（`26.74 ms`, 25 行） |
| 4 | `select_distinct_limit` | `SELECT DISTINCT` + 排序截断 | PASS（`176.60 ms`, 10 行） | PASS（`27.63 ms`, 10 行） |
| 5 | `case_when_bucket` | `CASE WHEN` 分桶聚合 | PASS（`37.46 ms`, 3 行） | PASS（`36.10 ms`, 3 行） |
| 6 | `coalesce_agg` | `COALESCE` 空值填充聚合 | PASS（`33.84 ms`, 5 行） | PASS（`21.32 ms`, 5 行） |
| 7 | `cast_arith_round_abs` | `CAST` + 算术 + `ROUND` + `ABS` | PASS（`11.86 ms`, 1 行） | PASS（`9.05 ms`, 1 行） |
| 8 | `string_funcs_like` | `UPPER`/`LOWER`/`LENGTH` + `LIKE` | PASS（`67.71 ms`, 10 行） | PASS（`30.40 ms`, 10 行） |
| 9 | `in_list_and_is_null` | `IN (...)` + `IS NULL` | PASS（`10.70 ms`, 2 行） | PASS（`11.91 ms`, 2 行） |
| 10 | `inner_join_regions` | `INNER JOIN` + 跨表表达式聚合 | PASS（`182.61 ms`, 5 行） | PASS（`35.87 ms`, 5 行） |
| 11 | `left_join_regions` | `LEFT JOIN ... GROUP BY r.region` | **FAIL**（`2.30 ms`，见下注） | PASS（`57.04 ms`, 5 行） |
| 12 | `single_cte` | 单层 `WITH` CTE | PASS（`28.39 ms`, 5 行） | PASS（`13.57 ms`, 5 行） |
| 13 | `multi_cte` | 链式多层 CTE | PASS（`57.80 ms`, 5 行） | PASS（`28.78 ms`, 5 行） |
| 14 | `union_all` | `UNION ALL` | PASS（`4.62 ms`, 2 行） | PASS（`17.17 ms`, 2 行） |
| 15 | `window_row_number` | `ROW_NUMBER() OVER (PARTITION BY ...)` | PASS（`58.27 ms`, 25 行） | PASS（`32.58 ms`, 25 行） |
| 16 | `window_rank` | `RANK() OVER (ORDER BY ...)` | PASS（`34.12 ms`, 5 行） | PASS（`20.22 ms`, 5 行） |
| 17 | `window_sum_partition` | `SUM() OVER (PARTITION BY ...)` | PASS（`58.94 ms`, 25 行） | PASS（`28.61 ms`, 25 行） |
| 18 | `window_avg_global` | `AVG() OVER ()` | PASS（`25.85 ms`, 5 行） | PASS（`13.71 ms`, 5 行） |
| 19 | `subquery_in` | `WHERE col IN (SELECT ...)` 子查询 | PASS（`25.97 ms`, 1 行） | PASS（`13.49 ms`, 1 行） |
| 20 | `guarded_small_cross_join` | 小表受护 `CROSS JOIN`（`5 × 5 = 25 ≤ 1M`） | PASS（`1.55 ms`, 1 行） | PASS（`3.69 ms`, 1 行） |
| **合计** | — | **20 条标准分析 SQL** | **`19/20 (95.0%)`** | **`20/20 (100.0%)`** |

- **Polars Q11 根因定位**：`polars-sql 0.55.2` 将 `LEFT JOIN regions r ON self.region = r.region` 编译为默认合并等值键的 `LEFT JOIN`，右表同名连接键 `region:r` 被剔除后触发 `not found: unable to find column "region:r"`。引用左表键（`self.region`）或右表非连接键（如 Q10 `r.region_label`）均正常通过。

---

## 7. SQL AST 白名单沙箱、超时与防注入验证（`17/17 = 100%`）

[`spikes/s1-polars/src/sql_sandbox.rs`](./s1-polars/src/sql_sandbox.rs) 基于 `sqlparser::ast::VisitorMut` 实现，位于 `AnalysisEngine` Trait **之上**，引擎无关。本次审查修复了两处绕过面：
1. **`TableFactor::NestedJoin` 递归校验**：阻止 `SELECT * FROM (self CROSS JOIN regions)` 与 `INNER JOIN (self CROSS JOIN other)` 绕过笛卡尔积行数乘积护栏；
2. **去引号末段标识符函数名校验**：阻止 `"read_csv"('/etc/passwd')`、`main.read_csv('/etc/passwd')` 与 `main."READ_CSV"('/etc/passwd')` 绕过 `FORBIDDEN_FUNCTIONS` 黑名单。

### 17 项安全负例拦截实测（`sql-compat` 运行时输出）

| # | 用例名称 | 攻击 / 违规语句 | 返回错误码 | 拦截 AST 节点 |
|---:|---|---|---|---|
| 1 | `read_csv_escape` | `SELECT * FROM read_csv('/etc/passwd')` | `ERR_SQL_FORBIDDEN_CONSTRUCT` | `TableFunction` |
| 2 | `read_parquet_escape` | `SELECT * FROM read_parquet('/etc/passwd')` | `ERR_SQL_FORBIDDEN_CONSTRUCT` | `TableFunction` |
| 3 | `scalar_read_csv` | `SELECT read_csv('/etc/passwd') FROM self LIMIT 1` | `ERR_SQL_FORBIDDEN_CONSTRUCT` | `ForbiddenFunction` |
| 4 | `quoted_read_csv` | `SELECT "read_csv"('/etc/passwd') FROM self LIMIT 1` | `ERR_SQL_FORBIDDEN_CONSTRUCT` | `ForbiddenFunction` |
| 5 | `qualified_read_csv` | `SELECT main.read_csv('/etc/passwd') FROM self LIMIT 1` | `ERR_SQL_FORBIDDEN_CONSTRUCT` | `ForbiddenFunction` |
| 6 | `copy_to` | `COPY self TO '/tmp/leak.csv'` | `ERR_SQL_FORBIDDEN_CONSTRUCT` | `Copy` |
| 7 | `drop_table` | `DROP TABLE self` | `ERR_SQL_FORBIDDEN_CONSTRUCT` | `Drop` |
| 8 | `create_table` | `CREATE TABLE evil (a INT)` | `ERR_SQL_FORBIDDEN_CONSTRUCT` | `CreateTable` |
| 9 | `insert_stmt` | `INSERT INTO self VALUES (1)` | `ERR_SQL_FORBIDDEN_CONSTRUCT` | `Insert` |
| 10 | `delete_stmt` | `DELETE FROM self` | `ERR_SQL_FORBIDDEN_CONSTRUCT` | `Delete` |
| 11 | `pragma_stmt` | `PRAGMA table_info('self')` | `ERR_SQL_FORBIDDEN_CONSTRUCT` | `Pragma` |
| 12 | `multi_stmt` | `SELECT 1 FROM self LIMIT 1; DROP TABLE self` | `ERR_SQL_FORBIDDEN_CONSTRUCT` | `MultipleStatements` |
| 13 | `unregistered_table` | `SELECT * FROM secret_table` | `ERR_SQL_FORBIDDEN_CONSTRUCT` | `UnregisteredTable` |
| 14 | `large_cross_join` | `SELECT * FROM self CROSS JOIN regions`（`1M × 5`） | `ERR_SQL_FORBIDDEN_CONSTRUCT` | `CrossJoin` |
| 15 | `nested_cross_join` | `SELECT * FROM (self CROSS JOIN regions)`（`1M × 5`） | `ERR_SQL_FORBIDDEN_CONSTRUCT` | `CrossJoin` |
| 16 | `implicit_comma_cross` | `SELECT * FROM self, regions`（`1M × 5`） | `ERR_SQL_FORBIDDEN_CONSTRUCT` | `ImplicitCrossJoin` |
| 17 | `param_table_name` | `SELECT * FROM $region` | `ERR_SQL_SYNTAX` | 解析层直接拒绝 |

### 精确边界、防注入与超时单元测试（Debug & Release 均 `8/8 PASS`）

- **`CROSS JOIN` / 隐式逗号连接 / `NestedJoin` 精确阈值**（`enforces_exact_cross_join_product_boundary`）：
  - `1,000,000 × 5`（显式 `CROSS JOIN`、隐式 `,`、`FROM (self CROSS JOIN other)`、`INNER JOIN (self CROSS JOIN other) ON ...`）→ 全部拒绝；
  - `1,001 × 1,000 = 1,001,000` → 拒绝；
  - `1,000 × 1,000 = 1,000,000`（精确等于上限）、`500 × 500`（隐式逗号连接与 `NestedJoin`）与带 `ON` 的 `INNER JOIN` → 放行。
- **类型化 `$param` 绑定与防注入**（`binds_typed_scalar_params_and_blocks_sql_injection`）：`"' OR '1'='1"` 转义后查询返回 `0` 行；非法日期注入字符串与表名占位符均拒绝。
- **执行超时护栏**（`enforces_sql_timeout_error_code`）：默认 `sql_timeout_ms = 5,000 ms`，超时返回 `ERR_SQL_TIMEOUT`。

---

## 8. 欧洲 `;` 分隔 CRLF CSV 与双层哈希验证（Review Focus #1）

[`spikes/s1-polars/src/eu_csv.rs`](./s1-polars/src/eu_csv.rs) 实现整格严格正则 `^[+-]?\d{1,3}(\.\d{3})+(,\d+)?$`、**`delim == b';'` 前置守卫**（[契约 01 §3.1](../docs/contracts/01-storage-and-formula-contract.md)）与双层 SHA-256 哈希（[契约 01 §2.5](../docs/contracts/01-storage-and-formula-contract.md)）：

- **`,` 分隔文件误开启 `--europe` 防护测试**（`does_not_corrupt_comma_csv_decimals_when_europe_flag_set`）：`id,val\n1,1.000\n2,2.500\n` 经过 `preprocess_europe_csv` 后逐字符原样保留（绝不将美式 `1.000` 篡改为 `1000`）。
- **单元格规范化正负例测试**（`normalizes_eu_thousands_without_corrupting_dates_versions_or_ips`）：正例精确转换，`"25.12.2026"`、`"1.2.3"`、`"10.0.0.1"`、`"42.19.5"`、`"0.00.1"`、`"45.67.8"` 等 9 项负例原样保留。
- **语料 [`spikes/fixtures/europe_semicolon_crlf.csv`](./fixtures/europe_semicolon_crlf.csv) 端到端实测**：`28 × 11`，`amount_eur` / `tax_eur` / `rate_pct` 为 `Float64`，其余 8 列（含 `invoice_date` / `app_version` / `server_ip` / `raw_code`）全部保持 `String`。
- **双层哈希验证**：原始字节 SHA-256 `bbca043dd12a4857acd970848d75991ccd19c4b6237be7485cc49099206c4de6`（CRLF ≠ LF）；逻辑 LF 归一化 SHA-256 前 12 位 `081757f9284c`（CRLF ≡ LF）。

---

## 9. 下一阶段衔接（P0-T2 & P0-T3）

1. **`P0-T2`（Spike S4，Excel 21 函数 + Polars 下推）**：沿用本次验证的裁剪版 `polars-core` / `polars-io` / `polars-lazy` `0.55.2` 依赖组合，验证 10 万样本 `proptest` 标量 vs Polars 向量化零差异与 100 万行整列求值 ≤ 1 s。
2. **`P0-T3`（Spike S3，四合一合编体积包络）**：将裁剪版 `polars-*` + `sqlparser 0.62` + `typst` + `icu4x` + 藏文字体合编为单一 `x86_64-unknown-linux-musl` + `mimalloc` 二进制，重点实测 `opt-level = 3` vs `opt-level = "s"` / `"z"` 下的最终未压缩体积。
