---
title: "RabenFolio 2026 Q4 三语综合基准报告 (Trilingual Benchmark)"
author: "RabenFolio Architecture Team"
date: "2026-12-25"
lang: "zh-CN"
params:
  region: "APAC"
  fiscal_quarter: "2026-Q4"
page:
  paper: "A4"
  header:
    left: "{{title}}"
    center: "{{section}}"
    right: "{{date}}"
  footer:
    left: "RabenFolio"
    center: "{{author}}"
    right: "{{page}} / {{total_pages}}"
---

<a id="executive-summary"></a>
# 1. 执行摘要 / Executive Summary / གནད་བསྡུས་སྙན་ཞུ།

本报告为 RabenFolio Phase 0 **Spike S3**（内嵌 Typst PDF、双引擎公式对照、Mermaid 渲染评测与藏文排版验证）的综合基准语料。当前参数化区域为 `APAC`（`2026-Q4`），文档同时覆盖简体中文（`zh-CN`）、英文（`en`）与藏文（`bo`，含 `ཧཱུྃ` 与 `བསྒྲུབས` 等深叠加音节及 tsheg `་` 分隔符）。

This report exercises dual-engine HTML/PDF consistency, inline math ($E = mc^2$, $\sum_{k=1}^{n} k = n(n+1)/2$, $\alpha + \beta = \gamma$, $\sigma = \sqrt{\operatorname{Var}(X)}$, $PV = FV/(1+r)^n$, $P(A \mid B) = P(B \mid A)P(A)/P(B)$, $e^{i\pi}+1=0$, $a^2+b^2=c^2$, $\lambda = h/p$, $\text{ROI} = (R-C)/C$), Mermaid diagrams, landscape inserts, Typst escaping, and raw HTML degradation. See the [Tibetan Corpus](./tibetan-corpus.md) and jump back to [Executive Summary](#executive-summary).

བོད་ཡིག་དཔེ་མཚོན། ལྷ་ས་དང་ཨེ་ཤེ་ཡ་ཞི་བདེ་རྒྱ་མཚོའི་ཁུལ་གྱི་ ༢༠༢༦ ལོའི་དུས་ཚིགས་བཞི་པའི་གྲངས་ཐོ་དབྱེ་ཞིབ་སྙན་ཞུ། བསྒྲུབས་པའི་སྤྲུལ་སྐུ་དང་ཧཱུྃ་ཡིག་སོགས་ཀྱི་བརྩེགས་ཡིག་གི་མཐོ་ཚད་དང་ཚེག་བར་ཕྲེང་བཅད་ཚང་མ་ཆད་ལྷག་མེད་པར་འཆར་དགོས།

## 1.1 区域核心指标 / Regional KPI Summary

| 区域 (Region) | 藏文标注 (bo) | Orders | Revenue (USD) | Margin (%) | YoY Growth | Note |
| --- | --- | ---: | ---: | ---: | ---: | --- |
| APAC | ཨེ་ཤེ་ཡ་ཞི་བདེ | 412,500 | 48,420,100.00 | 31.4% | +24.8% | Tokyo (+44.1%) & Singapore |
| EMEA | ཡོ་རོབ་དང་ཨ་ཧྥེ་རི་ཁ | 248,100 | 31,150,420.50 | 28.9% | +12.3% | Semi-colon CSV parity |
| AMER | ཨ་མེ་རི་ཁ | 219,800 | 29,880,750.00 | 29.7% | +15.6% | US Letter print check |
| TIBET-CN | བོད་ལྗོངས | 64,200 | 7,940,310.25 | 33.2% | +38.5% | Deep stack `བསྒྲུབས` |
| LATAM | ལ་ཏིང་ཨ་མེ་རི་ཁ | 55,400 | 5,610,080.00 | 25.1% | +9.4% | Decimal comma test |

## 1.2 Typst 特殊字符转义与防注入测试表 / Typst Escaping Test

> Every literal symbol in the table below must render verbatim as text in PDF — never execute as Typst markup or file read directives.

| Case | Raw Input Payload | Expected Typst Behavior |
| --- | --- | --- |
| Hash directive | `#read("../../etc/passwd")` | Rendered as literal text; zero filesystem access |
| Dollar math | `$100 + $200 = $300` | Rendered as currency text; no math mode crash |
| At reference | `@shared/warehouse-sales.csv` | Rendered as literal text; no label error |
| Angle brackets | `<tag attr="x">val</tag>` | Escaped text inside cell |
| Backslash | `C:\Users\demo\report.md` | Escaped literal backslashes |
| Emphasis chars | `a * b_1 * c_2` | Preserved without broken italic/bold tokens |
| Combined payload | `#import "evil.typ": * @foo $bar \ <baz>` | Completely inert plain text |

## 1.3 内联 HTML 白名单与超白名单降级测试 / Inline HTML Subset & Degradation

Whitelisted inline HTML subset (Contract 03 §1.1.1):<br>
Chemical formula H<sub>2</sub>O and exponent E = mc<sup>2</sup>, shortcut <kbd>Ctrl</kbd>+<kbd>P</kbd>, highlighted <mark>key finding</mark>, and <u>underlined audit note</u>.

<details>
<summary>Expandable Methodology Note (whitelisted details/summary)</summary>
All cross-machine digests (`source_sha12` and `section_sha`) normalize UTF-8 text line endings from CRLF to LF before SHA-256 hashing.
</details>

<div style="border: 1px solid #888; padding: 12px; background: #f8f5ef;">
<strong>Over-whitelist Raw HTML Block (Expected: W_RAW_HTML_DEGRADED in Typst PDF):</strong>
Custom styled div containers fall outside the Typst PDF inline HTML whitelist and must degrade cleanly to a bordered text/callout block.
</div>

# 2. 架构与工作流图示 / Mermaid Diagrams

## 2.1 数据编译管线流程图 (Flowchart)

```mermaid
flowchart LR
    A[Markdown .md + CSV .csv] --> B[raben-core AST Parser]
    B --> C{Target Engine}
    C -->|HTML| D[Single-File HTML + CSP]
    C -->|PDF| E[TypstWorld Sandbox + PDF]
    C -->|XLSX| F[rust_xlsxwriter Workbook]
    D --> G[data-raben-cite Lineage]
    E --> H[ToUnicode Tibetan Check]
```

## 2.2 四阶段 ChangeSet 提交时序图 (Sequence Diagram)

```mermaid
sequenceDiagram
    participant Agent as MCP Agent
    participant Core as raben-core
    participant Disk as Workspace Disk
    Agent->>Core: propose_edit(target, patch)
    Core->>Core: PREPARE (zstd snapshot + tmp fsync)
    Core->>Disk: COMMIT (rename data + meta.json)
    Core->>Core: FINALIZE (refresh cache/state)
    Core-->>Agent: accepted (manifest updated)
```

## 2.3 安全沙箱分流图 (Flowchart 2)

```mermaid
flowchart TD
    In[Incoming Request] --> Trust{Workspace Trusted?}
    Trust -->|No| Downgrade[Force review + W_UNTRUSTED_AUTO_POLICY_DOWNGRADED]
    Trust -->|Yes| Control{Protected Control Path?}
    Control -->|Yes| Deny[Reject ERR_PATH_ESCAPE]
    Control -->|No| Sql{SQL AST Whitelist?}
    Sql -->|Fail| DenySql[Reject ERR_SQL_FORBIDDEN_CONSTRUCT]
    Sql -->|Pass| Exec[Execute Sandboxed Query]
```

<!-- pagebreak -->

<!-- page: landscape -->
# 3. 横向宽表插页 / Landscape Financial Appendix

> Wrapped in `<!-- page: landscape -->` ... `<!-- page: portrait -->` (Contract 03 §1.1.1). Must render as a flipped landscape A4 page in Typst PDF and `@page landscape` in HTML print.

| Period | Entity | Region | Channel | Units | Gross Rev | Discounts | Net Rev | COGS | Gross Profit | OpEx | EBITDA |
| --- | --- | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 2026-Q1 | RF-JP | APAC | Direct | 42,100 | 5,052,000 | 252,600 | 4,799,400 | 1,679,790 | 3,119,610 | 1,210,000 | 1,909,610 |
| 2026-Q1 | RF-CN | APAC | Partner | 61,400 | 6,140,000 | 491,200 | 5,648,800 | 2,033,568 | 3,615,232 | 1,420,000 | 2,195,232 |
| 2026-Q1 | RF-BO | TIBET-CN | Edu | 14,200 | 1,704,000 | 85,200 | 1,618,800 | 518,016 | 1,100,784 | 410,000 | 690,784 |
| 2026-Q1 | RF-DE | EMEA | Direct | 38,900 | 4,668,000 | 186,720 | 4,481,280 | 1,568,448 | 2,912,832 | 1,180,000 | 1,732,832 |
| 2026-Q1 | RF-US | AMER | Online | 55,300 | 6,636,000 | 331,800 | 6,304,200 | 2,206,470 | 4,097,730 | 1,605,000 | 2,492,730 |
| 2026-Q2 | RF-JP | APAC | Direct | 46,800 | 5,616,000 | 280,800 | 5,335,200 | 1,867,320 | 3,467,880 | 1,290,000 | 2,177,880 |
| 2026-Q2 | RF-CN | APAC | Partner | 68,200 | 6,820,000 | 545,600 | 6,274,400 | 2,258,784 | 4,015,616 | 1,510,000 | 2,505,616 |
| 2026-Q2 | RF-BO | TIBET-CN | Edu | 15,900 | 1,908,000 | 95,400 | 1,812,600 | 580,032 | 1,232,568 | 445,000 | 787,568 |
| 2026-Q2 | RF-DE | EMEA | Direct | 41,500 | 4,980,000 | 199,200 | 4,780,800 | 1,673,280 | 3,107,520 | 1,225,000 | 1,882,520 |
| 2026-Q2 | RF-US | AMER | Online | 59,100 | 7,092,000 | 354,600 | 6,737,400 | 2,358,090 | 4,379,310 | 1,690,000 | 2,689,310 |
| 2026-Q3 | RF-JP | APAC | Direct | 51,400 | 6,168,000 | 308,400 | 5,859,600 | 2,050,860 | 3,808,740 | 1,350,000 | 2,458,740 |
| 2026-Q3 | RF-FR | EMEA | Partner | 29,700 | 3,564,000 | 213,840 | 3,350,160 | 1,172,556 | 2,177,604 | 890,000 | 1,287,604 |
| 2026-Q4 | RF-JP | APAC | Direct | 58,900 | 7,068,000 | 353,400 | 6,714,600 | 2,350,110 | 4,364,490 | 1,480,000 | 2,884,490 |
| 2026-Q4 | RF-BO | TIBET-CN | Edu | 18,400 | 2,208,000 | 110,400 | 2,097,600 | 671,232 | 1,426,368 | 485,000 | 941,368 |
| 2026-Q4 | RF-BR | LATAM | Online | 24,600 | 2,460,000 | 172,200 | 2,287,800 | 915,120 | 1,372,680 | 590,000 | 782,680 |
| 2026-Q4 | RF-US | AMER | Online | 63,400 | 7,608,000 | 380,400 | 7,227,600 | 2,529,660 | 4,697,940 | 1,780,000 | 2,917,940 |

<!-- page: portrait -->

# 4. 200 条常用 LaTeX 公式黄金语料 / 200-Formula Golden Benchmark

> Target (ADR-0004): `LaTeX -> Typst math` direct conversion rate `>= 90%`; remaining formulas fall back cleanly to KaTeX pre-rendered SVG (`W_FORMULA_FALLBACK_SVG`).

## 4.001 Algebra & Finance

**F001 (Algebra & Finance)** — 黄金公式验证条目 #1：

$$
x = \frac{-b \pm \sqrt{b^2 - 4ac}}{2a}
$$

**F002 (Algebra & Finance)** — 黄金公式验证条目 #2：

$$
(a + b)^2 = a^2 + 2ab + b^2
$$

**F003 (Algebra & Finance)** — 黄金公式验证条目 #3：

$$
(a - b)^2 = a^2 - 2ab + b^2
$$

**F004 (Algebra & Finance)** — 黄金公式验证条目 #4：

$$
a^2 - b^2 = (a - b)(a + b)
$$

**F005 (Algebra & Finance)** — 黄金公式验证条目 #5：

$$
(a + b)^3 = a^3 + 3a^2b + 3ab^2 + b^3
$$

**F006 (Algebra & Finance)** — 黄金公式验证条目 #6：

$$
a^3 + b^3 = (a + b)(a^2 - ab + b^2)
$$

**F007 (Algebra & Finance)** — 黄金公式验证条目 #7：

$$
a^3 - b^3 = (a - b)(a^2 + ab + b^2)
$$

**F008 (Algebra & Finance)** — 黄金公式验证条目 #8：

$$
\sum_{k=1}^{n} k = \frac{n(n+1)}{2}
$$

**F009 (Algebra & Finance)** — 黄金公式验证条目 #9：

$$
\sum_{k=1}^{n} k^2 = \frac{n(n+1)(2n+1)}{6}
$$

**F010 (Algebra & Finance)** — 黄金公式验证条目 #10：

$$
\sum_{k=1}^{n} k^3 = \left(\frac{n(n+1)}{2}\right)^2
$$

<!-- pagebreak -->

**F011 (Algebra & Finance)** — 黄金公式验证条目 #11：

$$
\sum_{k=0}^{n-1} a r^k = a \frac{1 - r^n}{1 - r}
$$

**F012 (Algebra & Finance)** — 黄金公式验证条目 #12：

$$
\sum_{k=0}^{\infty} a r^k = \frac{a}{1 - r}, \quad |r| < 1
$$

**F013 (Algebra & Finance)** — 黄金公式验证条目 #13：

$$
\log_b(xy) = \log_b x + \log_b y
$$

**F014 (Algebra & Finance)** — 黄金公式验证条目 #14：

$$
\log_b\left(\frac{x}{y}\right) = \log_b x - \log_b y
$$

**F015 (Algebra & Finance)** — 黄金公式验证条目 #15：

$$
\log_b(x^p) = p \log_b x
$$

**F016 (Algebra & Finance)** — 黄金公式验证条目 #16：

$$
\log_b x = \frac{\ln x}{\ln b}
$$

**F017 (Algebra & Finance)** — 黄金公式验证条目 #17：

$$
PV = \frac{FV}{(1 + r)^n}
$$

**F018 (Algebra & Finance)** — 黄金公式验证条目 #18：

$$
FV = PV \left(1 + \frac{r}{m}\right)^{mt}
$$

**F019 (Algebra & Finance)** — 黄金公式验证条目 #19：

$$
NPV = \sum_{t=0}^{T} \frac{CF_t}{(1 + r)^t} - C_0
$$

**F020 (Algebra & Finance)** — 黄金公式验证条目 #20：

$$
PMT = P \frac{r(1+r)^n}{(1+r)^n - 1}
$$

<!-- pagebreak -->

**F021 (Algebra & Finance)** — 黄金公式验证条目 #21：

$$
EAR = \left(1 + \frac{APR}{m}\right)^m - 1
$$

**F022 (Algebra & Finance)** — 黄金公式验证条目 #22：

$$
ROI = \frac{R - C}{C} \times 100\%
$$

**F023 (Algebra & Finance)** — 黄金公式验证条目 #23：

$$
\text{CAGR} = \left(\frac{V_f}{V_i}\right)^{1/n} - 1
$$

**F024 (Algebra & Finance)** — 黄金公式验证条目 #24：

$$
\text{Margin} = \frac{\text{Revenue} - \text{Cost}}{\text{Revenue}}
$$

**F025 (Algebra & Finance)** — 黄金公式验证条目 #25：

$$
e^{i\pi} + 1 = 0
$$

**F026 (Algebra & Finance)** — 黄金公式验证条目 #26：

$$
(1 + x)^n = \sum_{k=0}^{n} \binom{n}{k} x^k
$$

**F027 (Algebra & Finance)** — 黄金公式验证条目 #27：

$$
|x + y| \le |x| + |y|
$$

**F028 (Algebra & Finance)** — 黄金公式验证条目 #28：

$$
\frac{x_1 + x_2 + \dots + x_n}{n} \ge \sqrt[n]{x_1 x_2 \cdots x_n}
$$

**F029 (Algebra & Finance)** — 黄金公式验证条目 #29：

$$
F_n = \frac{\phi^n - \psi^n}{\sqrt{5}}, \quad \phi = \frac{1+\sqrt{5}}{2}
$$

**F030 (Algebra & Finance)** — 黄金公式验证条目 #30：

$$
WACC = \frac{E}{V} r_e + \frac{D}{V} r_d (1 - T_c)
$$

<!-- pagebreak -->

## 4.031 Calculus & Analysis

**F031 (Calculus & Analysis)** — 黄金公式验证条目 #31：

$$
\lim_{x \to 0} \frac{\sin x}{x} = 1
$$

**F032 (Calculus & Analysis)** — 黄金公式验证条目 #32：

$$
\lim_{n \to \infty} \left(1 + \frac{1}{n}\right)^n = e
$$

**F033 (Calculus & Analysis)** — 黄金公式验证条目 #33：

$$
\lim_{x \to 0} \frac{e^x - 1}{x} = 1
$$

**F034 (Calculus & Analysis)** — 黄金公式验证条目 #34：

$$
f'(x) = \lim_{h \to 0} \frac{f(x + h) - f(x)}{h}
$$

**F035 (Calculus & Analysis)** — 黄金公式验证条目 #35：

$$
\frac{d}{dx}\left(x^n\right) = n x^{n-1}
$$

**F036 (Calculus & Analysis)** — 黄金公式验证条目 #36：

$$
\frac{d}{dx}\left(e^x\right) = e^x
$$

**F037 (Calculus & Analysis)** — 黄金公式验证条目 #37：

$$
\frac{d}{dx}\left(\ln x\right) = \frac{1}{x}
$$

**F038 (Calculus & Analysis)** — 黄金公式验证条目 #38：

$$
\frac{d}{dx}\left(\sin x\right) = \cos x
$$

**F039 (Calculus & Analysis)** — 黄金公式验证条目 #39：

$$
\frac{d}{dx}\left(\cos x\right) = -\sin x
$$

**F040 (Calculus & Analysis)** — 黄金公式验证条目 #40：

$$
\frac{d}{dx}\left(\tan x\right) = \sec^2 x
$$

<!-- pagebreak -->

**F041 (Calculus & Analysis)** — 黄金公式验证条目 #41：

$$
\frac{d}{dx}\left(u v\right) = u' v + u v'
$$

**F042 (Calculus & Analysis)** — 黄金公式验证条目 #42：

$$
\frac{d}{dx}\left(\frac{u}{v}\right) = \frac{u' v - u v'}{v^2}
$$

**F043 (Calculus & Analysis)** — 黄金公式验证条目 #43：

$$
\frac{df}{dx} = \frac{df}{du} \cdot \frac{du}{dx}
$$

**F044 (Calculus & Analysis)** — 黄金公式验证条目 #44：

$$
\int_a^b f(x)\,dx = F(b) - F(a)
$$

**F045 (Calculus & Analysis)** — 黄金公式验证条目 #45：

$$
\int x^n\,dx = \frac{x^{n+1}}{n+1} + C, \quad n \neq -1
$$

**F046 (Calculus & Analysis)** — 黄金公式验证条目 #46：

$$
\int \frac{1}{x}\,dx = \ln|x| + C
$$

**F047 (Calculus & Analysis)** — 黄金公式验证条目 #47：

$$
\int e^{ax}\,dx = \frac{1}{a} e^{ax} + C
$$

**F048 (Calculus & Analysis)** — 黄金公式验证条目 #48：

$$
\int u\,dv = uv - \int v\,du
$$

**F049 (Calculus & Analysis)** — 黄金公式验证条目 #49：

$$
\int_{-\infty}^{\infty} e^{-x^2}\,dx = \sqrt{\pi}
$$

**F050 (Calculus & Analysis)** — 黄金公式验证条目 #50：

$$
\int_0^{\infty} x^{s-1} e^{-x}\,dx = \Gamma(s)
$$

<!-- pagebreak -->

**F051 (Calculus & Analysis)** — 黄金公式验证条目 #51：

$$
e^x = \sum_{n=0}^{\infty} \frac{x^n}{n!}
$$

**F052 (Calculus & Analysis)** — 黄金公式验证条目 #52：

$$
\sin x = \sum_{n=0}^{\infty} \frac{(-1)^n x^{2n+1}}{(2n+1)!}
$$

**F053 (Calculus & Analysis)** — 黄金公式验证条目 #53：

$$
\cos x = \sum_{n=0}^{\infty} \frac{(-1)^n x^{2n}}{(2n)!}
$$

**F054 (Calculus & Analysis)** — 黄金公式验证条目 #54：

$$
f(x) = \sum_{n=0}^{\infty} \frac{f^{(n)}(a)}{n!}(x - a)^n
$$

**F055 (Calculus & Analysis)** — 黄金公式验证条目 #55：

$$
\nabla f = \left(\frac{\partial f}{\partial x}, \frac{\partial f}{\partial y}, \frac{\partial f}{\partial z}\right)
$$

**F056 (Calculus & Analysis)** — 黄金公式验证条目 #56：

$$
\nabla \cdot \mathbf{F} = \frac{\partial F_x}{\partial x} + \frac{\partial F_y}{\partial y} + \frac{\partial F_z}{\partial z}
$$

**F057 (Calculus & Analysis)** — 黄金公式验证条目 #57：

$$
\Delta u = \frac{\partial^2 u}{\partial x^2} + \frac{\partial^2 u}{\partial y^2}
$$

**F058 (Calculus & Analysis)** — 黄金公式验证条目 #58：

$$
\oint_{\partial \Omega} \mathbf{F} \cdot d\mathbf{r} = \iint_{\Omega} (\nabla \times \mathbf{F}) \cdot d\mathbf{S}
$$

**F059 (Calculus & Analysis)** — 黄金公式验证条目 #59：

$$
\iiint_V (\nabla \cdot \mathbf{F})\,dV = \iint_{\partial V} \mathbf{F} \cdot d\mathbf{S}
$$

**F060 (Calculus & Analysis)** — 黄金公式验证条目 #60：

$$
\hat{f}(\xi) = \int_{-\infty}^{\infty} f(x) e^{-2\pi i x \xi}\,dx
$$

<!-- pagebreak -->

## 4.061 Linear Algebra

**F061 (Linear Algebra)** — 黄金公式验证条目 #61：

$$
A\mathbf{x} = \mathbf{b}
$$

**F062 (Linear Algebra)** — 黄金公式验证条目 #62：

$$
A\mathbf{v} = \lambda \mathbf{v}
$$

**F063 (Linear Algebra)** — 黄金公式验证条目 #63：

$$
\det(A - \lambda I) = 0
$$

**F064 (Linear Algebra)** — 黄金公式验证条目 #64：

$$
\det(AB) = \det(A)\det(B)
$$

**F065 (Linear Algebra)** — 黄金公式验证条目 #65：

$$
(AB)^T = B^T A^T
$$

**F066 (Linear Algebra)** — 黄金公式验证条目 #66：

$$
(AB)^{-1} = B^{-1} A^{-1}
$$

**F067 (Linear Algebra)** — 黄金公式验证条目 #67：

$$
\operatorname{tr}(A) = \sum_{i=1}^{n} A_{ii}
$$

**F068 (Linear Algebra)** — 黄金公式验证条目 #68：

$$
\operatorname{tr}(AB) = \operatorname{tr}(BA)
$$

**F069 (Linear Algebra)** — 黄金公式验证条目 #69：

$$
A = U \Sigma V^T
$$

**F070 (Linear Algebra)** — 黄金公式验证条目 #70：

$$
A = Q R, \quad Q^T Q = I
$$

<!-- pagebreak -->

**F071 (Linear Algebra)** — 黄金公式验证条目 #71：

$$
A = L U
$$

**F072 (Linear Algebra)** — 黄金公式验证条目 #72：

$$
A = P \Lambda P^{-1}
$$

**F073 (Linear Algebra)** — 黄金公式验证条目 #73：

$$
A^+ = (A^T A)^{-1} A^T
$$

**F074 (Linear Algebra)** — 黄金公式验证条目 #74：

$$
\|\mathbf{x}\|_2 = \sqrt{\sum_{i=1}^{n} x_i^2}
$$

**F075 (Linear Algebra)** — 黄金公式验证条目 #75：

$$
\|\mathbf{x}\|_1 = \sum_{i=1}^{n} |x_i|
$$

**F076 (Linear Algebra)** — 黄金公式验证条目 #76：

$$
\|\mathbf{x}\|_\infty = \max_i |x_i|
$$

**F077 (Linear Algebra)** — 黄金公式验证条目 #77：

$$
\|A\|_F = \sqrt{\sum_{i=1}^{m}\sum_{j=1}^{n} |a_{ij}|^2}
$$

**F078 (Linear Algebra)** — 黄金公式验证条目 #78：

$$
\langle \mathbf{u}, \mathbf{v} \rangle = \mathbf{u}^T \mathbf{v} = \|\mathbf{u}\|_2 \|\mathbf{v}\|_2 \cos\theta
$$

**F079 (Linear Algebra)** — 黄金公式验证条目 #79：

$$
|\langle \mathbf{u}, \mathbf{v} \rangle| \le \|\mathbf{u}\|_2 \|\mathbf{v}\|_2
$$

**F080 (Linear Algebra)** — 黄金公式验证条目 #80：

$$
\operatorname{rank}(A) + \operatorname{nullity}(A) = n
$$

<!-- pagebreak -->

**F081 (Linear Algebra)** — 黄金公式验证条目 #81：

$$
\kappa(A) = \|A\| \|A^{-1}\| = \frac{\sigma_{\max}(A)}{\sigma_{\min}(A)}
$$

**F082 (Linear Algebra)** — 黄金公式验证条目 #82：

$$
A = \begin{pmatrix} a & b \\ c & d \end{pmatrix}
$$

**F083 (Linear Algebra)** — 黄金公式验证条目 #83：

$$
A^{-1} = \frac{1}{ad - bc} \begin{pmatrix} d & -b \\ -c & a \end{pmatrix}
$$

**F084 (Linear Algebra)** — 黄金公式验证条目 #84：

$$
I_3 = \begin{pmatrix} 1 & 0 & 0 \\ 0 & 1 & 0 \\ 0 & 0 & 1 \end{pmatrix}
$$

**F085 (Linear Algebra)** — 黄金公式验证条目 #85：

$$
R(\theta) = \begin{pmatrix} \cos\theta & -\sin\theta \\ \sin\theta & \cos\theta \end{pmatrix}
$$

**F086 (Linear Algebra)** — 黄金公式验证条目 #86：

$$
\mathbf{u} \times \mathbf{v} = \begin{vmatrix} \mathbf{i} & \mathbf{j} & \mathbf{k} \\ u_1 & u_2 & u_3 \\ v_1 & v_2 & v_3 \end{vmatrix}
$$

**F087 (Linear Algebra)** — 黄金公式验证条目 #87：

$$
\det(M) = \sum_{\sigma \in S_n} \operatorname{sgn}(\sigma) \prod_{i=1}^{n} M_{i,\sigma(i)}
$$

**F088 (Linear Algebra)** — 黄金公式验证条目 #88：

$$
\mathbf{x}_{k+1} = \mathbf{x}_k - \alpha \nabla f(\mathbf{x}_k)
$$

**F089 (Linear Algebra)** — 黄金公式验证条目 #89：

$$
\mathbf{w}^* = (X^T X + \lambda I)^{-1} X^T \mathbf{y}
$$

**F090 (Linear Algebra)** — 黄金公式验证条目 #90：

$$
\operatorname{proj}_{\mathbf{u}}(\mathbf{v}) = \frac{\mathbf{v} \cdot \mathbf{u}}{\mathbf{u} \cdot \mathbf{u}} \mathbf{u}
$$

<!-- pagebreak -->

## 4.091 Probability & Statistics

**F091 (Probability & Statistics)** — 黄金公式验证条目 #91：

$$
P(A \mid B) = \frac{P(B \mid A) P(A)}{P(B)}
$$

**F092 (Probability & Statistics)** — 黄金公式验证条目 #92：

$$
P(A \cup B) = P(A) + P(B) - P(A \cap B)
$$

**F093 (Probability & Statistics)** — 黄金公式验证条目 #93：

$$
P(B) = \sum_{i=1}^{k} P(B \mid A_i) P(A_i)
$$

**F094 (Probability & Statistics)** — 黄金公式验证条目 #94：

$$
\mathbb{E}[X] = \sum_x x \, P(X = x)
$$

**F095 (Probability & Statistics)** — 黄金公式验证条目 #95：

$$
\mathbb{E}[X] = \int_{-\infty}^{\infty} x f(x)\,dx
$$

**F096 (Probability & Statistics)** — 黄金公式验证条目 #96：

$$
\operatorname{Var}(X) = \mathbb{E}[X^2] - (\mathbb{E}[X])^2
$$

**F097 (Probability & Statistics)** — 黄金公式验证条目 #97：

$$
\operatorname{Cov}(X, Y) = \mathbb{E}[(X - \mu_X)(Y - \mu_Y)]
$$

**F098 (Probability & Statistics)** — 黄金公式验证条目 #98：

$$
\rho_{X,Y} = \frac{\operatorname{Cov}(X, Y)}{\sigma_X \sigma_Y}
$$

**F099 (Probability & Statistics)** — 黄金公式验证条目 #99：

$$
\bar{x} = \frac{1}{n} \sum_{i=1}^{n} x_i
$$

**F100 (Probability & Statistics)** — 黄金公式验证条目 #100：

$$
s^2 = \frac{1}{n-1} \sum_{i=1}^{n} (x_i - \bar{x})^2
$$

<!-- pagebreak -->

**F101 (Probability & Statistics)** — 黄金公式验证条目 #101：

$$
z = \frac{x - \mu}{\sigma}
$$

**F102 (Probability & Statistics)** — 黄金公式验证条目 #102：

$$
f(x) = \frac{1}{\sigma\sqrt{2\pi}} \exp\left(-\frac{(x - \mu)^2}{2\sigma^2}\right)
$$

**F103 (Probability & Statistics)** — 黄金公式验证条目 #103：

$$
P(X = k) = \binom{n}{k} p^k (1 - p)^{n-k}
$$

**F104 (Probability & Statistics)** — 黄金公式验证条目 #104：

$$
P(X = k) = \frac{\lambda^k e^{-\lambda}}{k!}
$$

**F105 (Probability & Statistics)** — 黄金公式验证条目 #105：

$$
f(x; \lambda) = \lambda e^{-\lambda x}, \quad x \ge 0
$$

**F106 (Probability & Statistics)** — 黄金公式验证条目 #106：

$$
P(|X - \mu| \ge k\sigma) \le \frac{1}{k^2}
$$

**F107 (Probability & Statistics)** — 黄金公式验证条目 #107：

$$
\frac{\bar{X}_n - \mu}{\sigma / \sqrt{n}} \xrightarrow{d} \mathcal{N}(0, 1)
$$

**F108 (Probability & Statistics)** — 黄金公式验证条目 #108：

$$
CI = \bar{x} \pm z_{\alpha/2} \frac{s}{\sqrt{n}}
$$

**F109 (Probability & Statistics)** — 黄金公式验证条目 #109：

$$
t = \frac{\bar{x} - \mu_0}{s / \sqrt{n}}
$$

**F110 (Probability & Statistics)** — 黄金公式验证条目 #110：

$$
\chi^2 = \sum_{i=1}^{k} \frac{(O_i - E_i)^2}{E_i}
$$

<!-- pagebreak -->

**F111 (Probability & Statistics)** — 黄金公式验证条目 #111：

$$
R^2 = 1 - \frac{\sum_{i}(y_i - \hat{y}_i)^2}{\sum_{i}(y_i - \bar{y})^2}
$$

**F112 (Probability & Statistics)** — 黄金公式验证条目 #112：

$$
RMSE = \sqrt{\frac{1}{n} \sum_{i=1}^{n} (y_i - \hat{y}_i)^2}
$$

**F113 (Probability & Statistics)** — 黄金公式验证条目 #113：

$$
MAE = \frac{1}{n} \sum_{i=1}^{n} |y_i - \hat{y}_i|
$$

**F114 (Probability & Statistics)** — 黄金公式验证条目 #114：

$$
H(X) = -\sum_{x} p(x) \log_2 p(x)
$$

**F115 (Probability & Statistics)** — 黄金公式验证条目 #115：

$$
D_{KL}(P \parallel Q) = \sum_{x} P(x) \log \frac{P(x)}{Q(x)}
$$

**F116 (Probability & Statistics)** — 黄金公式验证条目 #116：

$$
p_i = \frac{e^{z_i}}{\sum_{j=1}^{K} e^{z_j}}
$$

**F117 (Probability & Statistics)** — 黄金公式验证条目 #117：

$$
\sigma(x) = \frac{1}{1 + e^{-x}}
$$

**F118 (Probability & Statistics)** — 黄金公式验证条目 #118：

$$
\mathcal{L}(\theta) = \prod_{i=1}^{n} p(x_i; \theta)
$$

**F119 (Probability & Statistics)** — 黄金公式验证条目 #119：

$$
\ell(\theta) = \sum_{i=1}^{n} \log p(x_i; \theta)
$$

**F120 (Probability & Statistics)** — 黄金公式验证条目 #120：

$$
AIC = 2k - 2\ln(\hat{L})
$$

<!-- pagebreak -->

## 4.121 Discrete Math & CS

**F121 (Discrete Math & CS)** — 黄金公式验证条目 #121：

$$
\binom{n}{k} = \frac{n!}{k!(n-k)!}
$$

**F122 (Discrete Math & CS)** — 黄金公式验证条目 #122：

$$
P(n, k) = \frac{n!}{(n-k)!}
$$

**F123 (Discrete Math & CS)** — 黄金公式验证条目 #123：

$$
\binom{n}{k} = \binom{n-1}{k-1} + \binom{n-1}{k}
$$

**F124 (Discrete Math & CS)** — 黄金公式验证条目 #124：

$$
C_n = \frac{1}{n+1} \binom{2n}{n}
$$

**F125 (Discrete Math & CS)** — 黄金公式验证条目 #125：

$$
|A \cup B| = |A| + |B| - |A \cap B|
$$

**F126 (Discrete Math & CS)** — 黄金公式验证条目 #126：

$$
\neg(P \land Q) \equiv (\neg P) \lor (\neg Q)
$$

**F127 (Discrete Math & CS)** — 黄金公式验证条目 #127：

$$
\neg(P \lor Q) \equiv (\neg P) \land (\neg Q)
$$

**F128 (Discrete Math & CS)** — 黄金公式验证条目 #128：

$$
\forall x \in S, \; P(x) \implies Q(x)
$$

**F129 (Discrete Math & CS)** — 黄金公式验证条目 #129：

$$
\exists x \in \mathbb{N} : x > n
$$

**F130 (Discrete Math & CS)** — 黄金公式验证条目 #130：

$$
a \equiv b \pmod{m}
$$

<!-- pagebreak -->

**F131 (Discrete Math & CS)** — 黄金公式验证条目 #131：

$$
a^{\varphi(m)} \equiv 1 \pmod{m}
$$

**F132 (Discrete Math & CS)** — 黄金公式验证条目 #132：

$$
a^{p-1} \equiv 1 \pmod{p}
$$

**F133 (Discrete Math & CS)** — 黄金公式验证条目 #133：

$$
\gcd(a, b) \cdot \operatorname{lcm}(a, b) = |ab|
$$

**F134 (Discrete Math & CS)** — 黄金公式验证条目 #134：

$$
\sum_{v \in V} \deg(v) = 2|E|
$$

**F135 (Discrete Math & CS)** — 黄金公式验证条目 #135：

$$
V - E + F = 2
$$

**F136 (Discrete Math & CS)** — 黄金公式验证条目 #136：

$$
T(n) = 2T(n/2) + O(n)
$$

**F137 (Discrete Math & CS)** — 黄金公式验证条目 #137：

$$
T(n) = T(n-1) + T(n-2) + O(1)
$$

**F138 (Discrete Math & CS)** — 黄金公式验证条目 #138：

$$
O(1) \subset O(\log n) \subset O(n) \subset O(n \log n) \subset O(n^2)
$$

**F139 (Discrete Math & CS)** — 黄金公式验证条目 #139：

$$
h(k) = (k \bmod m)
$$

**F140 (Discrete Math & CS)** — 黄金公式验证条目 #140：

$$
p_{\text{col}} \approx 1 - e^{-n(n-1)/(2m)}
$$

<!-- pagebreak -->

**F141 (Discrete Math & CS)** — 黄金公式验证条目 #141：

$$
H_{n} = \sum_{k=1}^{n} \frac{1}{k} \approx \ln n + \gamma
$$

**F142 (Discrete Math & CS)** — 黄金公式验证条目 #142：

$$
\zeta(s) = \sum_{n=1}^{\infty} \frac{1}{n^s} = \prod_{p} \frac{1}{1 - p^{-s}}
$$

**F143 (Discrete Math & CS)** — 黄金公式验证条目 #143：

$$
2^n > n^2, \quad \forall n \ge 5
$$

**F144 (Discrete Math & CS)** — 黄金公式验证条目 #144：

$$
\sum_{k=0}^{n} \binom{n}{k} = 2^n
$$

**F145 (Discrete Math & CS)** — 黄金公式验证条目 #145：

$$
d(u, v) \le d(u, w) + d(w, v)
$$

## 4.146 Physics & Engineering

**F146 (Physics & Engineering)** — 黄金公式验证条目 #146：

$$
F = m a
$$

**F147 (Physics & Engineering)** — 黄金公式验证条目 #147：

$$
E = m c^2
$$

**F148 (Physics & Engineering)** — 黄金公式验证条目 #148：

$$
E = \gamma m c^2, \quad \gamma = \frac{1}{\sqrt{1 - v^2/c^2}}
$$

**F149 (Physics & Engineering)** — 黄金公式验证条目 #149：

$$
F_g = G \frac{m_1 m_2}{r^2}
$$

**F150 (Physics & Engineering)** — 黄金公式验证条目 #150：

$$
F_e = k_e \frac{q_1 q_2}{r^2}
$$

<!-- pagebreak -->

**F151 (Physics & Engineering)** — 黄金公式验证条目 #151：

$$
K = \frac{1}{2} m v^2
$$

**F152 (Physics & Engineering)** — 黄金公式验证条目 #152：

$$
U = m g h
$$

**F153 (Physics & Engineering)** — 黄金公式验证条目 #153：

$$
p = m v
$$

**F154 (Physics & Engineering)** — 黄金公式验证条目 #154：

$$
P = \frac{dW}{dt} = \mathbf{F} \cdot \mathbf{v}
$$

**F155 (Physics & Engineering)** — 黄金公式验证条目 #155：

$$
V = I R
$$

**F156 (Physics & Engineering)** — 黄金公式验证条目 #156：

$$
P_e = V I = I^2 R
$$

**F157 (Physics & Engineering)** — 黄金公式验证条目 #157：

$$
P V = n R T
$$

**F158 (Physics & Engineering)** — 黄金公式验证条目 #158：

$$
\Delta U = Q - W
$$

**F159 (Physics & Engineering)** — 黄金公式验证条目 #159：

$$
\Delta S \ge \int \frac{\delta Q}{T}
$$

**F160 (Physics & Engineering)** — 黄金公式验证条目 #160：

$$
E_n = -\frac{13.6}{n^2}\,\text{eV}
$$

<!-- pagebreak -->

**F161 (Physics & Engineering)** — 黄金公式验证条目 #161：

$$
\lambda = \frac{h}{p}
$$

**F162 (Physics & Engineering)** — 黄金公式验证条目 #162：

$$
\Delta x \cdot \Delta p \ge \frac{\hbar}{2}
$$

**F163 (Physics & Engineering)** — 黄金公式验证条目 #163：

$$
i\hbar \frac{\partial \psi}{\partial t} = \hat{H} \psi
$$

**F164 (Physics & Engineering)** — 黄金公式验证条目 #164：

$$
\nabla \cdot \mathbf{E} = \frac{\rho}{\varepsilon_0}
$$

**F165 (Physics & Engineering)** — 黄金公式验证条目 #165：

$$
\nabla \cdot \mathbf{B} = 0
$$

**F166 (Physics & Engineering)** — 黄金公式验证条目 #166：

$$
\nabla \times \mathbf{E} = -\frac{\partial \mathbf{B}}{\partial t}
$$

**F167 (Physics & Engineering)** — 黄金公式验证条目 #167：

$$
\nabla \times \mathbf{B} = \mu_0 \mathbf{J} + \mu_0 \varepsilon_0 \frac{\partial \mathbf{E}}{\partial t}
$$

**F168 (Physics & Engineering)** — 黄金公式验证条目 #168：

$$
\frac{\partial^2 u}{\partial t^2} = c^2 \frac{\partial^2 u}{\partial x^2}
$$

**F169 (Physics & Engineering)** — 黄金公式验证条目 #169：

$$
\frac{\partial u}{\partial t} = \alpha \frac{\partial^2 u}{\partial x^2}
$$

**F170 (Physics & Engineering)** — 黄金公式验证条目 #170：

$$
SNR_{\text{dB}} = 10 \log_{10}\left(\frac{P_{\text{signal}}}{P_{\text{noise}}}\right)
$$

<!-- pagebreak -->

## 4.171 Advanced & Fallback

**F171 (Advanced & Fallback)** — 黄金公式验证条目 #171：

$$
f(x) = \begin{cases} x^2 & x \ge 0 \\ -x & x < 0 \end{cases}
$$

**F172 (Advanced & Fallback)** — 黄金公式验证条目 #172：

$$
\delta_{ij} = \begin{cases} 1 & i = j \\ 0 & i \neq j \end{cases}
$$

**F173 (Advanced & Fallback)** — 黄金公式验证条目 #173：

$$
\begin{aligned} a &= b + c \\ d &= e + f + g \end{aligned}
$$

**F174 (Advanced & Fallback)** — 黄金公式验证条目 #174：

$$
\begin{aligned} \frac{dx}{dt} &= \sigma(y - x) \\ \frac{dy}{dt} &= x(\rho - z) - y \\ \frac{dz}{dt} &= xy - \beta z \end{aligned}
$$

**F175 (Advanced & Fallback)** — 黄金公式验证条目 #175：

$$
\lim_{n \to \infty} f_n \xrightarrow{\text{a.s.}} f
$$

**F176 (Advanced & Fallback)** — 黄金公式验证条目 #176：

$$
X_n \xrightarrow{p} X
$$

**F177 (Advanced & Fallback)** — 黄金公式验证条目 #177：

$$
A \xrightarrow{T} B \xleftarrow{S} C
$$

**F178 (Advanced & Fallback)** — 黄金公式验证条目 #178：

$$
\overbrace{x + x + \cdots + x}^{n\text{ times}} = n x
$$

**F179 (Advanced & Fallback)** — 黄金公式验证条目 #179：

$$
\underbrace{a_1 + a_2 + \cdots + a_k}_{S_k} + a_{k+1} = S_{k+1}
$$

**F180 (Advanced & Fallback)** — 黄金公式验证条目 #180：

$$
\sum_{\substack{1 \le i \le n \\ i \neq j}} a_{ij} = b_j
$$

<!-- pagebreak -->

**F181 (Advanced & Fallback)** — 黄金公式验证条目 #181：

$$
\prod_{\substack{p \le N \\ p\text{ prime}}} p = \vartheta(N)
$$

**F182 (Advanced & Fallback)** — 黄金公式验证条目 #182：

$$
\cancel{x} + y = \cancel{x} + z \implies y = z
$$

**F183 (Advanced & Fallback)** — 黄金公式验证条目 #183：

$$
\mathcal{L}\{f(t)\} = \int_0^{\infty} e^{-st} f(t)\,dt
$$

**F184 (Advanced & Fallback)** — 黄金公式验证条目 #184：

$$
\mathcal{F}\{\delta(t)\} = 1
$$

**F185 (Advanced & Fallback)** — 黄金公式验证条目 #185：

$$
\operatorname*{arg\,min}_{\theta \in \Theta} \frac{1}{n} \sum_{i=1}^{n} L(f_\theta(x_i), y_i)
$$

**F186 (Advanced & Fallback)** — 黄金公式验证条目 #186：

$$
\operatorname*{arg\,max}_{y} P(y \mid x)
$$

**F187 (Advanced & Fallback)** — 黄金公式验证条目 #187：

$$
\operatorname{supp}(f) = \overline{\{x : f(x) \neq 0\}}
$$

**F188 (Advanced & Fallback)** — 黄金公式验证条目 #188：

$$
\|f\|_{L^p(\Omega)} = \left(\int_\Omega |f(x)|^p\,dx\right)^{1/p}
$$

**F189 (Advanced & Fallback)** — 黄金公式验证条目 #189：

$$
\tilde{x} = \hat{x} - \bar{x}
$$

**F190 (Advanced & Fallback)** — 黄金公式验证条目 #190：

$$
\vec{F} = q(\vec{E} + \vec{v} \times \vec{B})
$$

<!-- pagebreak -->

**F191 (Advanced & Fallback)** — 黄金公式验证条目 #191：

$$
\mathbf{H} = \begin{bmatrix} h_{11} & h_{12} \\ h_{21} & h_{22} \end{bmatrix}
$$

**F192 (Advanced & Fallback)** — 黄金公式验证条目 #192：

$$
\left. \frac{\partial f}{\partial x} \right|_{x = x_0} = 0
$$

**F193 (Advanced & Fallback)** — 黄金公式验证条目 #193：

$$
\sqrt{1 + \sqrt{1 + \sqrt{1 + x}}}
$$

**F194 (Advanced & Fallback)** — 黄金公式验证条目 #194：

$$
\frac{1}{1 + \frac{1}{1 + \frac{1}{1 + x}}}
$$

**F195 (Advanced & Fallback)** — 黄金公式验证条目 #195：

$$
\oint_C \frac{f(z)}{z - z_0}\,dz = 2\pi i f(z_0)
$$

**F196 (Advanced & Fallback)** — 黄金公式验证条目 #196：

$$
\operatorname{Res}(f, z_0) = \frac{1}{(m-1)!} \lim_{z \to z_0} \frac{d^{m-1}}{dz^{m-1}} \left((z - z_0)^m f(z)\right)
$$

**F197 (Advanced & Fallback)** — 黄金公式验证条目 #197：

$$
\mathbf{X} \otimes \mathbf{Y} = \sum_{i,j} x_i y_j (\mathbf{e}_i \otimes \mathbf{e}_j)
$$

**F198 (Advanced & Fallback)** — 黄金公式验证条目 #198：

$$
\langle \psi \mid \hat{A} \mid \psi \rangle = \int \psi^*(x) \hat{A} \psi(x)\,dx
$$

**F199 (Advanced & Fallback)** — 黄金公式验证条目 #199：

$$
G_{\mu\nu} + \Lambda g_{\mu\nu} = \frac{8\pi G}{c^4} T_{\mu\nu}
$$

**F200 (Advanced & Fallback)** — 黄金公式验证条目 #200：

$$
\text{BLAKE3}\left(\text{LF}(\text{UTF8}(s))\right)_{0..12} = \text{source\_sha12}
$$

<!-- pagebreak -->
