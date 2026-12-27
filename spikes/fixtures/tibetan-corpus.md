---
title: "བོད་ཡིག་ཡིག་གཟུགས་དང་པར་སྐྲུན་ཚོད་ལྟའི་གཞི་གྲངས"
author: "RabenFolio Typography Benchmark"
date: "2026-12-25"
lang: "bo"
page:
  paper: "A4"
  header:
    left: "{{title}}"
    center: "ADR-0012 · Spike S3"
    right: "{{date}}"
  footer:
    left: "RabenFolio"
    center: "{{author}}"
    right: "{{page}} / {{total_pages}}"
---

# བོད་ཡིག་གཏིང་ཟབ་བརྩེགས་ཡིག་དང་ཚེག་བར་ཕྲེང་བཅད་ཚོད་ལྟ།

འདི་ནི་ RabenFolio ཡི་ Spike S3 དང་ ADR-0012 ལྟར་བཟོས་པའི་བོད་ཡིག་པར་སྐྲུན་སྤུས་ཚད་དང་ PDF `ToUnicode` འདྲེན་བཤུའི་ཚད་གཞིའི་ཡིག་ཆ་ཡིན། འབྲེལ་ཡོད་གསུམ་སྐད་སྙན་ཞུར་ [Sample Report](./sample-report.md) ལ་གཟིགས་རོགས།

> **Important (ADR-0012):** Document body codepoints are intentionally stored verbatim without Unicode NFC rewriting. Combining vowels, subjoined consonants (`\p{M}`), and tsheg `་` (`U+0F0B`) must remain intact across Slug generation, line wrapping, HTML subsetting (GSUB/GPOS closure), and PDF text extraction.

## ༡། གཏིང་ཟབ་བརྩེགས་ཡིག་གི་དཔེ་མཚོན། (Deep Vertical Consonant Stacks)

གཤམ་གྱི་མིང་ཚིག་རྣམས་ལ་མགོ་འདོགས་དང་དབྱངས་བཞི་འཛོམས་པའི་བརྩེགས་ཡིག་ཡོད་པས། ཡིག་འཕྲེང་གི་མཐོ་ཚད་ `line-height: 1.7` དང་ Sheet དྲ་མིག་གི་མཐོ་ཚད་ `≥ 32px` ལ་བརྟེན་ནས་སྟེང་འོག་གི་རྟགས་མ་ཆད་པར་འཆར་དགོས།

- **བསྒྲུབས** — བ + ས + གྲ + ུ + བ + ས (deep stacked syllable with superscript `ས`, subjoined `ར`, vowel `ུ`)
- **བསྐྱེད** — superscript `ས`, subjoined `ཡ`, vowel `ེ`
- **སྤྲུལ** — superscript `ས`, subjoined `ར`, vowel `ུ`
- **བརྒྱད** — superscript `ར`, subjoined `ཡ`
- **བསྒྲགས** — superscript `ས`, subjoined `ར`, prefix `བ`, suffix `གས`
- **བརྩོན་འགྲུས** — combined consonant stacks with tsheg separator
- **བསྒྲུབས་པའི་སྤྲུལ་སྐུ** — chained multi-stack phrase
- **སྒྲུབ་བརྒྱུད** — lineage term with double deep stacking
- **བསྐྲུན་པ** — superscript `ས`, subjoined `ར`, vowel `ུ`
- **གློག་ཀླད** — computing term with subjoined `ལ` and vowel `ོ`
- **འབྲུག་ཡུལ** — proper noun with subjoined `ར` and vowel `ུ`
- **སློབ་གྲྭ** — education term with `ཝ་ཟུར` (`U+0FAD`) subjoined `ྭ`

### བསྐྱེད་རྫོགས་སྤྲུལ་སྐུའི་ཁ་བྱང་དཔེ་མཚོན། (Heading Slug `\p{L}\p{M}\p{N}` Retention)

ཚེག་བར་ `་` དང་དབྱངས་འདོགས་མང་བའི་ཁ་བྱང་འདི་དག་ NFC Slug བཟོ་སྐབས་ `\p{L}\p{M}\p{N}` རྒྱུན་འཁྱོངས་བྱེད་དགོས་ཤིང་། དབྱངས་དང་འདོགས་ཡིག་རྩ་མེད་དུ་འགྱུར་མི་རུང་།

## ༢། ལེགས་སྦྱར་སྒྲ་སྒྱུར་དང་སྔགས་ཡིག་བརྩེགས་མ། (Sanskrit & Mantric Transliteration)

ལེགས་སྦྱར་སྒྲ་སྒྱུར་ཡིག་འབྲུ་འདི་དག་གི་ GSUB/GPOS སྦྲེལ་སྟངས་དང་ PDF `ToUnicode` འགྲེལ་མཐུན་ནི་བརྒྱ་ཆ་བརྒྱ་ཐམ་པ་གཅིག་མཚུངས་ཡིན་དགོས།

- **ཧཱུྃ** (`\u0f67\u0f71\u0f74\u0f83` — `ha` + achung `ཱ` + `u` `ུ` + sna ldan `ྃ`)
- **ཨོཾ** (`om` with vowel `ོ` and nyi zla `ཾ`)
- **ཨཱཿ** (`ah` with achung `ཱ` and rnam bcad `ཿ`)
- **ཨོཾ་མ་ཎི་པདྨེ་ཧཱུྃ** (complete six-syllable mantra with `ཎ` retroflex and `པདྨེ` subjoined `མ`)
- **བཛྲ** (`vajra` with subjoined `ར`)
- **པདྨ** (`padma` with subjoined `མ`)
- **ཀྵ** (`ksha` with subjoined retroflex `ཥ`)
- **ཤྲཱི** (`shri` with subjoined `ར`, achung `ཱ`, vowel `ི`)
- **སྭཱ་ཧཱ** (`svaha` with `ཝ་ཟུར` and long vowels `ཱ`)

### ༢.༡ NFC མ་བསྒྱུར་བའི་ཚོད་ལྟའི་ཡིག་འབྲུ། (Non-NFC Preservation — ADR-0012)

> Stored verbatim on disk so tests can assert `raw_text != unicodedata.normalize("NFC", raw_text)` and confirm body codepoints are never NFC-rewritten:

- **ཧཱུྃ** (`\u0f67\u0f75\u0f83` — NFC decomposes `U+0F75` into `U+0F71 U+0F74`)
- **ཧཱུྃ** (`\u0f67\u0f74\u0f71\u0f83` — NFC reorders `U+0F74 U+0F71` into `U+0F71 U+0F74`)

## ༣། ཚེག་བར་ཕྲེང་བཅད་དང་དུམ་བུ་རིང་པོ། (Long Prose, Tsheg Wrapping & Shad)

བོད་ཀྱི་སྐད་ཡིག་དང་རྩོམ་རིག་ནི་གངས་ཅན་ལྗོངས་ཀྱི་ཤེས་རིག་གི་སྲོག་རྩ་ལྟ་བུ་ཡིན་ཞིང་། དེང་རབས་ཀྱི་གློག་ཀླད་དང་འཕྲུལ་རིག་གི་ལམ་ནས་ཡིག་གཟུགས་པར་སྐྲུན་དང་། གཞི་གྲངས་དབྱེ་ཞིབ། རང་འགུལ་སྙན་ཞུ་བཟོ་སྐྲུན་སོགས་ཀྱི་བྱ་བ་རྣམས་སྟབས་བདེ་བའི་ངང་ནས་སྒྲུབ་ཐུབ་པར་བྱེད་པ་ནི་གལ་ཆེའི་དོན་སྙིང་ལྡན་པ་ཞིག་ཡིན། ལྷག་པར་དུ་ཚིག་ཕྲེང་རིང་པོ་རྣམས་ཤོག་ལྷེའི་མཐའ་ལ་སླེབས་སྐབས། ཚེག་བར་ `་` ལས་མཚམས་བཅད་དེ་ཕྲེང་ཕྱི་མར་འབབ་དགོས་པ་ལས། སྦྱོར་བ་གཅིག་གི་མགོ་འདོགས་དང་དབྱངས་སོགས་དུམ་བུར་གཅོད་མི་རུང་། ཤད་གཅིག་ `།` དང་ཉིས་ཤད་ `༎` ཀྱི་སྔ་རྗེས་སུའང་བར་སྟོང་དང་སྟར་འགྲིག་ཚད་ལྡན་ཡོང་དགོས།

དེང་སྐབས་རྒྱལ་སྤྱིའི་ཚོགས་པ་དང་ཞིབ་འཇུག་སྡེ་ཚན་མང་པོས་བོད་རྒྱ་དབྱིན་གསུམ་གྱི་ཡིག་ཆ་མཉམ་དུ་བསྒྲིགས་ནས་སྙན་ཞུ་དང་དེབ་རིགས་འདོན་སྤེལ་བྱེད་བཞིན་ཡོད་པས། བསྒྲུབས་པའི་སྤྲུལ་སྐུ་དང་སྒྲུབ་བརྒྱུད་ཀྱི་ལོ་རྒྱུས། བརྩོན་འགྲུས་དང་ཤེས་རབ་ལྡན་པའི་སློབ་གྲྭ་ཁག་གི་སློབ་ཚན། འབྲུག་ཡུལ་དང་བོད་ལྗོངས་ཀྱི་ཚོང་དོན་དང་རིག་གཞུང་གི་གྲངས་ཐོ་བཅས་ཚང་མ་ CSV དང་ Markdown རྣམ་པ་གཙང་མར་ཉར་ཚགས་ཐུབ་པ་མ་ཟད། PDF ཡིག་ཆ་ཕྱིར་འདོན་བྱས་རྗེས་ཡིག་འབྲུ་རེ་རེ་བཞིན་འཚོལ་བཤེར་དང་འདྲེན་བཤུ་བྱེད་ཐུབ་དགོས༎

རྩོམ་ཡིག་འདིའི་ནང་དུ་མིང་ཚིག་དང་བརྗོད་པ་རིང་པོ་རྣམས་ཡིག་འཕྲེང་མང་པོར་བགོས་ནས་ Noto Sans Tibetan དང་ Noto Serif Tibetan དེ་བཞིན་ Jomolhari དང་ DDC Uchen བཅས་ཀྱི་དབྱིབས་གཟུགས། མིག་གི་སྙོམས་ཚད། དབྱངས་འདོགས་ཀྱི་བར་སྟོང་། དང་གློག་ཀླད་དང་ཤོག་ངོས་ཀྱི་ཀློག་བདེ་ཚད་ལ་དཔྱད་བསྡུར་བྱེད་རྒྱུ་ཡིན། དཔེར་ན་ `བསྒྲུབས` དང་ `བསྐྲུན་པ` དང་ `ཧཱུྃ` སོགས་དུས་གཅིག་ཏུ་གོང་འོག་ཏུ་བརྩེགས་སྐབས་ཕྲེང་བར་དོག་པོར་མི་འགྱུར་བ་དང་། ཨང་ཡིག་ `༢༠༢༦` དང་ `༡,༢༣༤.༥༦` དབྱིན་ཡིག་དང་མཉམ་དུ་འདྲེས་སྐབས་མཐོ་དམན་སྙོམས་པོར་འཆར་དགོས།

## ༤། བོད་ཀྱི་ཨང་ཀི་དང་ཡིག་ཆའི་རང་བཞིན། (Tibetan Numerals as Text)

ADR-0012 ལྟར་བོད་ཀྱི་ཨང་ཡིག་ `༠ ༡ ༢ ༣ ༤ ༥ ༦ ༧ ༨ ༩` (`U+0F20–U+0F29`) རྣམས་ CSV དང་སྤྱི་འགྲོས་ནང་གཏོང་སྐབས་ངོས་འཛིན་ལྟར་ **ཡིག་རྐྱང་（Text）** ལ་བརྩི་དགོས་ཤིང་། རང་འགུལ་གྱིས་ཨ་རབ་ཨང་ཀིར་བསྒྱུར་མི་རུང་།

- ལོ་ཚིགས། ༢༠༢༦ ལོའི་ཟླ་ ༡༢ ཚེས་ ༢༥ (`༢༠༢༦-༡༢-༢༥`)
- དཔེ་མཚོན་ཚད་གྲངས། `༡,༢༣༤.༥༦` · `༩༨༧.༦༥` · `༠༩-༢༥`
- གློག་རྡུལ་གྲངས་འབོར། `༠` · `༡` · `༢` · `༣` · `༤` · `༥` · `༦` · `༧` · `༨` · `༩`
- ཨ་རབ་དང་ཟུང་འབྲེལ། `2026 / ༢༠༢༦` · `Q4 / དུས་ཚིགས་བཞི་པ`

## ༥། བོད་རྒྱ་དབྱིན་གསུམ་གྱི་རེའུ་མིག་ཞེང་ཆེན། (Wide Multi-Column Tibetan Table)

| ཨང་རྟགས (ID) | སྡེ་ཚན (བོད་ཡིག) | ས་ཁུལ (Region) | སྤྱི་ཚོགས་མིང་ (中文) | བརྩེགས་ཡིག་དཔེ་མཚོན (Stacks) | བོད་ཨང་ (Text) | དངུལ་འབོར (USD) |
| --- | --- | --- | --- | --- | --- | ---: |
| BO-001 | ལྷ་སའི་དཔེ་མཛོད | Lhasa | 拉萨图书馆数字化 | བསྒྲུབས · སྤྲུལ་སྐུ | ༢༠༢༦-༠༡-༠༥ | 12,450.00 |
| BO-002 | གཞིས་ཀ་རྩེའི་སློབ་གྲྭ | Shigatse | 日喀则双语学校 | སློབ་གྲྭ · བརྩོན་འགྲུས | ༢༠༢༦-༠༢-༡༢ | 18,920.50 |
| BO-003 | ཆབ་མདོའི་རིག་གཞུང | Chamdo | 昌都文化档案库 | སྒྲུབ་བརྒྱུད · བསྐྲུན་པ | ༢༠༢༦-༠༣-༡༩ | 9,840.25 |
| BO-004 | ཉིང་ཁྲིའི་གསོ་རིག | Nyingchi | 林芝藏医药文献 | བརྒྱད · བསྒྲགས | ༢༠༢༦-༠༤-༠༣ | 21,300.00 |
| BO-005 | ནག་ཆུའི་གནམ་གཤིས | Nagqu | 那曲气象观测站 | གློག་ཀླད · བསྐྱེད | ༢༠༢༦-༠༥-༢༡ | 14,760.80 |
| BO-006 | མངའ་རིས་དཔྱད་ཞིབ | Ngari | 阿里古籍保护中心 | ཧཱུྃ · ཨོཾ་མ་ཎི་པདྨེ་ཧཱུྃ | ༢༠༢༦-༠༦-༠༨ | 16,210.00 |
| BO-007 | ཟི་ལིང་པར་ཁང | Xining | 西宁多语种出版 | ཤྲཱི · སྭཱ་ཧཱ | ༢༠༢༦-༠༧-༡༤ | 24,580.40 |
| BO-008 | རེབ་གོང་སྒྱུ་རྩལ | Rebgong | 热贡唐卡数字馆 | པདྨ · བཛྲ · ཀྵ | ༢༠༢༦-༠༨-༢༧ | 31,400.00 |
| BO-009 | བླ་བྲང་ཡིག་ཚང | Labrang | 拉卜楞寺古籍扫描 | བསྒྲུབས་པའི་སྤྲུལ་སྐུ | ༢༠༢༦-༠༩-༠༩ | 28,950.75 |
| BO-010 | སྡེ་དགེ་པར་ཁང | Derge | 德格印经院数字镜像 | བསྒྲུབས · ཨཱཿ | ༢༠༢༦-༡༠-༡༥ | 39,120.00 |
| BO-011 | དར་རྩེ་མདོའི་ཚོང་ལས | Kangding | 康定区域物流表 | འབྲུག་ཡུལ · སློབ་གྲྭ | ༢༠༢༦-༡༡-༠༢ | 15,340.60 |
| BO-012 | ཤང་གེ་རི་ལའི་ལྟེ་གནས | Shangri-La | 香格里拉生态报告 | བརྩོན་འགྲུས · གློག་ཀླད | ༢༠༢༦-༡༡-༡༨ | 19,880.10 |
| BO-013 | པེ་ཅིང་ཞིབ་འཇུག་ཁང | Beijing | 北京藏学研究中心 | ཧཱུྃ · བསྐྲུན་པ | ༢༠༢༦-༡༢-༠༡ | 42,600.00 |
| BO-014 | ཁྲེང་ཏུའི་མཁོ་སྤྲོད | Chengdu | 成都西南数据中心 | སྒྲུབ་བརྒྱུད · བརྒྱད | ༢༠༢༦-༡༢-༡༢ | 27,490.90 |
| BO-015 | ཨོ་སོ་ལོའི་སྒྱུར་བ | Oslo | 国际语言学协作组 | ཨོཾ · བཛྲ · ཧཱུྃ | ༢༠༢༦-༡༢-༢༥ | 11,750.35 |

## ༦། ཕ་སྐད་ཀློག་མཁན་གྱི་ཡིག་གཟུགས་དཔྱད་བསྡུར་དུམ་བུ། (Native-Speaker Typography Review Passage)

> **དཔྱད་བསྡུར་བཀོད་སྒྲིག (Review Guide):** Compare `Noto Sans Tibetan` (`fonts-noto-core`) vs. `Noto Serif Tibetan` vs. `Jomolhari` / `DDC Uchen` (see [fonts/README.md](./fonts/README.md)) across headings, running prose, verse, and dense tabular cells below.

### ཁ་བྱང་དང་ཚིགས་བཅད་དཔེ་མཚོན། (Heading & Verse)

> བློ་གྲོས་དྲི་མེད་འོད་ཟེར་སྟོང་འབར་བའི༎  
> གསུང་རབ་ཡིག་ཚོགས་གློག་གི་འཕྲུལ་དུ་བཀོད༎  
> ཨོཾ་ཨཱཿཧཱུྃ་གི་དབྱངས་འདོགས་མ་ཉམས་པར༎  
> བསྒྲུབས་པའི་སྤྲུལ་སྐུས་ཤེས་རིག་སྤེལ་བར་ཤོག༎

### དཔྱད་མཆན་བསྡུ་ལེན་རེའུ་མིག (Review Checklist Placeholder)

| Criterion | Noto Sans Tibetan | Noto Serif Tibetan | Jomolhari / DDC Uchen | Notes |
| --- | --- | --- | --- | --- |
| Deep stack legibility (`བསྒྲུབས`, `ཧཱུྃ`) | Pending | Pending | Pending | Verify zero glyph collisions |
| Optical size balance with Latin & CJK (`1.08×`) | Pending | Pending | Pending | Mixed prose & tables |
| Tsheg (`་`) spacing & wrapping rhythm | Pending | Pending | Pending | Long paragraphs |
| Table density at `32px` min row height | Pending | Pending | Pending | Check descender clipping |
| PDF copy-paste (`ToUnicode`) fidelity | Pending | Pending | Pending | Automated + manual spot check |
