# Spike S4 实测报告：Excel 21 函数权威语义、Polars 下推与跨表级联/易失冻结（→ ADR-0005）

- **对应任务**：`P0-T2`（[实施计划](../docs/implementation-plan.md)）
- **关联决策与契约**：[ADR-0005](../docs/adr.md#adr-0005) · [ADR-0012](../docs/adr.md#adr-0012) · [契约 01 §2.5 / §6](../docs/contracts/01-storage-and-formula-contract.md)
- **原型代码与测试**：[`spikes/s4-formula/Cargo.toml`](./s4-formula/Cargo.toml) · [`parser.rs`](./s4-formula/src/parser.rs) · [`eval_scalar.rs`](./s4-formula/src/eval_scalar.rs) · [`pushdown.rs`](./s4-formula/src/pushdown.rs) · [`cascade.rs`](./s4-formula/src/cascade.rs) · [`excel_corpus.rs`](./s4-formula/tests/excel_corpus.rs) · [`proptest_pushdown.rs`](./s4-formula/tests/proptest_pushdown.rs)
- **测试日期**：2026-12-26（macOS Apple Silicon `aarch64-apple-darwin`, `rustc 1.100.0`）

---

## 1. 结论摘要与 ADR-0005 裁决

| ADR-0005 验收项 | 量化目标 | 实测结果 | 判定 |
|---|---|---|---|
| 首批 21 核心函数 Excel 兼容语料（[`formula-corpus.csv`](./fixtures/formula-corpus.csv)） | ≥ 500 条，`100%` 通过 | **`529 / 529 (100.0%)`**（`0.00s` release） | **PASS** |
| `SUM / AVERAGE / COUNT / IF / ROUND` 标量 vs Polars 下推 `proptest` 差分 | `100,000` 样本零差异 | **`150,000 / 150,000`（`100k` 混合类型 + `50k` 显式 `used_polars == true` 纯下推），`0` 差异** | **PASS** |
| 1M 行整列 `=[@qty]*[@unit_price]` Polars 下推求值耗时 | `≤ 1,000 ms` | **`0.53 ms` 中位数**（`[0.43, 0.53, 2.00] ms`） | **PASS（快 ~1,880×）** |
| `ROUND` 二进制浮点 vs Excel 十进制 half-away-from-zero 探测 | 实测并消除静默偏差 | 检出 **`2` 处偏差**（`±1.005` → Polars `±1.0` vs Excel `±1.01`）；仅 `num_digits == 0` 放行下推 | **PASS** |
| `row_key` 主键行锚定重定位（插行/删行/排序/重复键） | 唯一命中自动迁移，异常上报漂移 | `1` 条迁移 + `2` 条漂移（`MissingKey` / `DuplicateKey`）精准分离 | **PASS** |
| 跨 CSV `formula-deps.json` 拓扑级联与环路检测 | 有序级联 + 真实数值传播 + `ERR_FORMULA_CYCLE` | `APAC (100→250) → Summary (200→500) → Board (250→550)` 闭环通过，环路报 **`ERR_FORMULA_CYCLE`** | **PASS** |
| `TODAY()` / `NOW()` 易失函数冻结语义 | 默认打开/重建 `0` diff，显式触发才推进 | 冻结与显式 `recalculate_volatile = true` 均通过 | **PASS** |

### ADR-0005 最终建议

1. **锁定 `raben-core` 公式引擎为“Excel 标量权威语义 + 受护 Polars 白名单下推”双层架构**：
   - `SUM`、`AVERAGE`、`COUNT` 对纯数值/可空列直接下推 Polars 向量化算子；遇到文本（含藏文数字 `༠–༩`）、布尔或 7 种错误码混合列时无损回退标量权威解释器。
   - **关键实测发现**：Polars `0.55.2` 原生 `RoundMode::HalfAwayFromZero` 在二进制浮点欠射样本 `1.005` / `-1.005` 上分别返回 `1.0` / `-1.0`（而非 Excel 十进制 half-away-from-zero 的 `1.01` / `-1.01`）。`pushdown_round` 与 `compile_column_expr` 现已统一收敛为**纯静态/类型白名单（零参考实现预过滤与二次纠偏）**：仅放行 `num_digits == 0` 的纯有限数值列直通 Polars `round(0, HalfAwayFromZero)`，其余 `num_digits != 0` 与混合类型一律走十进制权威路径。
2. **传递给 Phase 1（Option A `crates/raben-core/src/sheet_csv/formula/`）的 3 项硬性工程输入**：
   - `parser.rs` 需保留 3 条关键 Excel 语法规则：① 幂运算 `^` 为**左结合**（`2^3^2 = 64`）；② 裸未知标识符直接映射 `#NAME?`；③ `0^(-1)` 映射 `#DIV/0!`。
   - `INDEX(range, 0, col)` / `INDEX(range, row, 0)` 须支持整列/整行切片透传给聚合函数（如 `SUM(INDEX(A1:C3, 0, 2))`）；负数行列号报 `#VALUE!` 而非 `#REF!`。
   - `polars-lazy 0.55.2` 启用 `"strings"` feature 时必须同时启用 `"temporal"`（否则触发 `polars-expr` 内部缺少 `polars_time` 编译错误）。

---

## 2. 环境、依赖裁剪与门禁结果

- **宿主机**：macOS Apple Silicon（`aarch64-apple-darwin`）
- **工具链**：`rustc 1.100.0 (0ef1bc386 2026-11-09)`，`cargo 1.100.0`
- **依赖裁剪**：沿用 `P0-T1` 验证的子 crate 方案（`polars-core`、`polars-io`、`polars-lazy`、`polars-ops` `0.55.2`，`default-features = false`），零伞包 `polars`、零 `polars-stream`、零网络栈。
- **质量门禁**：
  - `cargo fmt --manifest-path spikes/s4-formula/Cargo.toml --check`：**`0` 差异**
  - `cargo clippy --manifest-path spikes/s4-formula/Cargo.toml --all-targets -- -D warnings`：**`0` 告警**（`csv` 仅用于集成测试，已移至 `[dev-dependencies]`）
  - `cargo test --manifest-path spikes/s4-formula/Cargo.toml --release`：**`4/4` 语料与端到端级联测试通过 + `10/10`（共 `150,000` 样本）`proptest` 差分测试通过**

---

## 3. 529 条 Excel 兼容语料覆盖（21 个核心函数）

覆盖首批全部 21 个核心函数及统一错误码（`#REF!`、`#DIV/0!`、`#VALUE!`、`#NAME?`、`#N/A`、`#NUM!`、`#CYCLE!`）：

- **聚合与统计**：`SUM`、`AVERAGE`、`COUNT`、`COUNTA`、`MIN`、`MAX`（区分区域参数忽略文本/布尔/藏文数字与直接标量强制转换规则）；
- **数值与舍入**：`ROUND`（15 位有效数字 + 十进制 half-away-from-zero，覆盖 `±1.005`、`±2.15`、负 `num_digits`）、`ABS`；
- **逻辑与容错**：`IF`（短路与空参位）、`AND` / `OR`（非短路错误传播）、`NOT`、`IFERROR`（捕获全部 7 种错误含 `#CYCLE!`，空单元格归一化为 `0`）；
- **条件统计与查找**：`SUMIF`、`COUNTIF`（比较符、`*`/`?` 通配符、`~` 转义、大小写不敏感、错误匹配）、`VLOOKUP`（精确/近似）、`INDEX`（1D/2D/整行/整列切片）、`MATCH`（`0`/`1`/`-1`）；
- **文本与藏文护栏**：`CONCAT`（2D 行主序拼接）、`LEN`（UTF-16 码元计数，藏文 `བོད་ཡིག = 7`、`ཧཱུྃ = 4`）、`TRIM`（仅折叠 ASCII `0x20`，不破坏藏文叠加音节）。

### 语料首轮验证即刻捕获并修复的 6 项 Excel 边界差异

| 语料 ID | 公式 | 初版行为 | 权威修复（100% 对齐 Excel） |
|---|---|---|---|
| `IFERROR-006` / `VLOOKUP-018` / `INDEX-013` | 引用空单元格 | 返回 `Empty` | 返回 `Number(0)` |
| `INDEX-010` / `INDEX-011` | `INDEX(A1:C3,-1,1)` | 返回 `#REF!` | 负索引返回 `#VALUE!` |
| `INDEX-018` / `INDEX-019` | `SUM(INDEX(A1:C3,0,2))` | 报错 `#REF!` | 支持 `row=0`/`col=0` 整列/整行数组切片 |
| `ERRORS-002` | `=FOOBAR` | 返回 `#VALUE!` | 裸未知标识符返回 `#NAME?` |
| `ERRORS-011` | `=0^(-1)` | 返回 `#NUM!` | 返回 `#DIV/0!` |
| `ERRORS-020` | `=2^3^2` | 返回 `512`（右结合） | Excel 幂运算**左结合**返回 `64` |

---

## 4. `proptest` 15 万样本差分测试与 Polars `ROUND` 实测

对 [`proptest_pushdown.rs`](./s4-formula/tests/proptest_pushdown.rs) 运行两层共 **`150,000` 组**随机差分测试：
1. **混合类型全覆盖（`5 × 20,000 = 100,000` 组）**：含空值、负数、边界小数 `±1.005`/`±2.15`/`±2.5`、文本、藏文数字 `༢༠༢༦`、布尔及全部 7 种错误码；
2. **纯下推路径强断言（`5 × 10,000 = 50,000` 组）**：每条样本强制 `prop_assert!(used_polars)`，确保 100% 真实经过 Polars 引擎并与 Excel 标量权威零差异。

| 测试函数 | 覆盖路径 | 随机样本数 | 差异数 |
|---|---|---:|---:|
| `prop_sum_zero_divergence` | 混合类型（下推 + 回退） | `20,000` | **`0`** |
| `prop_average_zero_divergence` | 混合类型（下推 + 回退） | `20,000` | **`0`** |
| `prop_count_zero_divergence` | 混合类型（下推 + 回退） | `20,000` | **`0`** |
| `prop_if_zero_divergence` | 混合类型（下推 + 回退） | `20,000` | **`0`** |
| `prop_round_zero_divergence` | 混合类型 + `digits ∈ [-3, 4]` | `20,000` | **`0`** |
| `prop_sum_polars_direct` | **强制 `used_polars == true`** | `10,000` | **`0`** |
| `prop_average_polars_direct` | **强制 `used_polars == true`** | `10,000` | **`0`** |
| `prop_count_polars_direct` | **强制 `used_polars == true`** | `10,000` | **`0`** |
| `prop_if_polars_direct` | **强制 `used_polars == true`** | `10,000` | **`0`** |
| `prop_round_zero_digits_polars_direct` | **强制 `used_polars == true`（`num_digits == 0`）** | `10,000` | **`0`** |
| **合计** | — | **`150,000`** | **`0`** |

### Polars `ROUND` 探测原始输出（`s4-formula probe-round`）

```text
DIFF val=1.005 digits=2: excel=1.01 polars=1
DIFF val=-1.005 digits=2: excel=-1.01 polars=-1
```

---

## 5. 百万行整列下推性能基准（`sales_1m.csv`）

执行命令：`spikes/s4-formula/target/release/s4-formula bench-1m spikes/fixtures/sales_1m.csv`（预加载 `1,000,000 × 18` DataFrame 后，执行 3 次纯表达式下推取中位数）：

```json
{
  "formula": "=[@qty]*[@unit_price]",
  "gross_sum": 10957320387.629993,
  "median_ms": 0.5311250000000001,
  "round_probe_diffs": 2,
  "rows": 1000000,
  "runs_ms": [0.43262500000000004, 0.5311250000000001, 2.004958]
}
```

- **结论**：1,000,000 行整列算术表达式下推耗时中位数仅 **`0.53 ms`**，远低于 `ADR-0005` 规定的 **`1,000 ms`** 上限（余量 > 1,800×）。

---

## 6. 下一阶段衔接（P0-T3）

1. **`P0-T3`（Spike S3，内嵌 Typst PDF + 藏文排版 + 四合一合编体积）**：使用本机已补齐的 `NotoSerifTibetan-Regular.ttf` / `Jomolhari-Regular.ttf` 与 `cargo-zigbuild` 交叉编译 `x86_64-unknown-linux-musl` 四合一单二进制实测体积包络。
