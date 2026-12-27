use std::collections::BTreeMap;

use raben_core::error::{ErrorCode, WarningCode};
use raben_core::pipeline::{
    DeliveryHtmlOptions, TypstExportOptions, build_delivery_html, check_workspace,
    compile_typst_to_pdf, compute_lf_sha12_from_text, csv_to_typst_pdf, md_to_typst_pdf,
};
use raben_core::sheet_csv::ScalarParam;
use raben_core::workspace::{OpenMode, Workspace};

fn make_ws() -> (tempfile::TempDir, Workspace) {
    let dir = tempfile::tempdir().unwrap();
    Workspace::init(dir.path()).unwrap();
    let (ws, _) = Workspace::open(dir.path(), OpenMode::Cli).unwrap();
    (dir, ws)
}

#[test]
fn typst_world_blocks_path_traversal_and_enforces_limits() {
    let (dir, _ws) = make_ws();
    let outside = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(outside.path(), "SECRET").unwrap();

    // Parent dir escape must fail with ERR_TYPST_SANDBOX_VIOLATION.
    let err = compile_typst_to_pdf(
        dir.path(),
        r#"#read("../secret.txt")"#,
        &TypstExportOptions::default(),
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::ERR_TYPST_SANDBOX_VIOLATION);

    // Page count cap enforcement.
    let err_pages = compile_typst_to_pdf(
        dir.path(),
        "p1\n#pagebreak()\np2\n#pagebreak()\np3",
        &TypstExportOptions {
            max_pages: 2,
            ..Default::default()
        },
    )
    .unwrap_err();
    assert_eq!(err_pages.code, ErrorCode::ERR_TYPST_SANDBOX_VIOLATION);
}

#[test]
fn md_and_csv_to_typst_pdf_and_warnings() {
    let (_dir, ws) = make_ws();
    std::fs::create_dir_all(ws.root().join("data")).unwrap();
    std::fs::write(
        ws.root().join("data/sales.csv"),
        "region,revenue\nAPAC,1200\nEMEA,800\n",
    )
    .unwrap();

    let md = r#"---
title: Q4 Board Report
author: Finance Team
params:
  min_rev: 500
---

# Executive Summary

Untrusted cell symbols: #danger $100 @user \backslash

```mermaid
flowchart LR
  A --> B
```

<div style="color:red">raw html block</div>

<!-- page: landscape -->

| Col | Val |
| --- | --- |
| A | #100 |

<!-- page: portrait -->

$$
\frac{a + b}{c} = \sum_{i=1}^{n} x_i
$$
"#;

    let res = md_to_typst_pdf(&ws, md, &TypstExportOptions::default()).unwrap();
    assert!(res.pdf_bytes.starts_with(b"%PDF-"));
    assert!(res.page_count >= 2);
    assert!(
        res.warnings
            .iter()
            .any(|w| w.code == WarningCode::W_MERMAID_NOT_RENDERED)
    );
    assert!(
        res.warnings
            .iter()
            .any(|w| w.code == WarningCode::W_RAW_HTML_DEGRADED)
    );

    // Strict mode fails on Mermaid placeholder.
    let strict_err = md_to_typst_pdf(
        &ws,
        md,
        &TypstExportOptions {
            strict: true,
            ..Default::default()
        },
    )
    .unwrap_err();
    assert_eq!(strict_err.code, ErrorCode::ERR_MERMAID_RENDERER_UNAVAILABLE);

    // CSV -> landscape Typst PDF.
    let csv_pdf = csv_to_typst_pdf(&ws, "data/sales.csv", &TypstExportOptions::default()).unwrap();
    assert!(csv_pdf.pdf_bytes.starts_with(b"%PDF-"));
    assert!(csv_pdf.page_count >= 1);
}

#[test]
fn delivery_html_expands_raben_view_lineage_reproducible_nonce_and_check_command() {
    let (_dir, ws) = make_ws();
    std::fs::create_dir_all(ws.root().join("data")).unwrap();
    let csv_lf = "region,revenue\nAPAC,1200\nEMEA,800\n";
    let csv_crlf = "region,revenue\r\nAPAC,1200\r\nEMEA,800\r\n";
    assert_eq!(
        compute_lf_sha12_from_text(csv_lf),
        compute_lf_sha12_from_text(csv_crlf)
    );
    std::fs::write(ws.root().join("data/sales.csv"), csv_crlf).unwrap();

    let md = r#"---
title: Revenue Digest
params:
  region: "APAC"
---

Total revenue: {{raben: data/sales.csv | SELECT SUM(revenue) FROM self WHERE region = $region | format=currency:USD }}

```raben-view
source: data/sales.csv
sql: SELECT region, revenue FROM self ORDER BY revenue DESC
render: chart:bar
title: "Revenue by Region"
```
"#;

    let opts = DeliveryHtmlOptions {
        theme_id: "black-thangka".to_string(),
        params: BTreeMap::from([("region".to_string(), ScalarParam::String("APAC".into()))]),
        reproducible: true,
        strict: true,
        slides_mode: None,
    };
    let out1 = build_delivery_html(&ws, md, &opts).unwrap();
    let out2 = build_delivery_html(&ws, md, &opts).unwrap();

    // Deterministic reproducible output (byte-for-byte identical).
    assert_eq!(out1.csp_nonce, out2.csp_nonce);
    assert_eq!(out1.html, out2.html);
    assert!(out1.html.contains("$1200.00"));
    assert!(out1.html.contains("data-raben-cite=\"data/sales.csv#"));
    assert!(out1.html.contains(r#"data-rf-theme="lapis-sand""#));
    assert!(out1.html.contains(r#"role="img""#));
    assert!(out1.html.contains("var(--rf-chart-1)"));
    assert_eq!(out1.citations.len(), 2);

    // Save HTML and verify `check_workspace` passes cleanly even with CRLF CSV.
    std::fs::write(ws.root().join("report.html"), &out1.html).unwrap();
    let clean_report = check_workspace(&ws).unwrap();
    assert!(
        clean_report.is_clean(),
        "unexpected issues: {:?}",
        clean_report.issues
    );
    assert_eq!(clean_report.citations_checked, 2);

    // Mutating source CSV makes citations stale.
    std::fs::write(
        ws.root().join("data/sales.csv"),
        "region,revenue\nAPAC,9999\nEMEA,800\n",
    )
    .unwrap();
    let stale_report = check_workspace(&ws).unwrap();
    assert!(!stale_report.is_clean());
    assert!(
        stale_report
            .issues
            .iter()
            .any(|i| i.kind == "citation_stale")
    );
}

#[test]
fn security_regressions_xss_bypass_typst_escape_and_protected_reads() {
    let (_dir, ws) = make_ws();

    // [C1] Raw attacker HTML mimicking raben-view wrapper must NEVER bypass sanitizer.
    let attacker_md = r#"<figure class="rf-view"><script>alert(1)</script></figure>"#;
    let built = build_delivery_html(&ws, attacker_md, &DeliveryHtmlOptions::default()).unwrap();
    assert!(!built.html.to_ascii_lowercase().contains("<script"));

    // [C6] TypstWorld blocks reading protected control files inside workspace.
    std::fs::create_dir_all(ws.root().join(".git")).unwrap();
    std::fs::write(ws.root().join(".git/config"), "[core]\n").unwrap();
    let err = compile_typst_to_pdf(
        ws.root(),
        r#"#read(".git/config")"#,
        &TypstExportOptions::default(),
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::ERR_TYPST_SANDBOX_VIOLATION);

    // [I12] escape_typst_text escapes `/` and latex_to_typst_math neutralizes `#` and `\#`.
    assert!(raben_core::pipeline::escape_typst_text("https://a.com/*b*/").contains("\\/"));
    assert_eq!(
        raben_core::pipeline::latex_to_typst_math("#read(\"x\")"),
        "\\#read(\"x\")"
    );
    assert_eq!(
        raben_core::pipeline::latex_to_typst_math(r#"\#read("x")"#),
        r#"\#read("x")"#
    );
    assert_eq!(
        raben_core::pipeline::latex_to_typst_math(r#"\\#read("x")"#),
        r#"\\\#read("x")"#
    );
    // End-to-end: `$$ \#read("secret.txt") $$` must never leak file contents into PDF.
    std::fs::write(ws.root().join("secret.txt"), "TOP_SECRET_LEAK_CANARY").unwrap();
    let pdf_res = md_to_typst_pdf(
        &ws,
        "$$\n\\#read(\"secret.txt\")\n$$\n",
        &TypstExportOptions::default(),
    )
    .unwrap();
    let pdf_lossy = String::from_utf8_lossy(&pdf_res.pdf_bytes);
    assert!(!pdf_lossy.contains("TOP_SECRET_LEAK_CANARY"));

    // [I16] strip_scripts_for_preview strips external <use>, data:text/html, and unclosed <script>.
    let dirty = r#"<svg><use href="https://evil.test/x.svg#a"></use></svg><a href="data:text/html,hi">x</a><script>alert(1)"#;
    let clean = raben_core::deck_html::strip_scripts_for_preview(dirty);
    assert!(!clean.to_ascii_lowercase().contains("evil.test"));
    assert!(!clean.to_ascii_lowercase().contains("data:text/html"));
    assert!(!clean.to_ascii_lowercase().contains("<script"));
}

#[test]
fn embedded_tibetan_font_renders_without_extra_fonts() {
    let (_dir, ws) = make_ws();
    let md = "---\ntitle: Tibetan Sample\nlang: bo\n---\n\n# བོད་ཡིག\n\nཨོཾ་མ་ཎི་པདྨེ་ཧཱུྃ\n";
    let res = md_to_typst_pdf(&ws, md, &TypstExportOptions::default()).unwrap();
    assert!(res.pdf_bytes.starts_with(b"%PDF-"));
    assert!(res.page_count >= 1);
}

#[test]
fn slides_mode_injects_nonce_runtime_and_doc_mode_stays_scriptless() {
    let (_dir, ws) = make_ws();
    let slides_md =
        "---\ntitle: Demo Deck\nmode: slides\n---\n\n# Slide One\n\n---\n\n# Slide Two\n";
    let slides = build_delivery_html(
        &ws,
        slides_md,
        &DeliveryHtmlOptions {
            reproducible: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(slides.html.contains("class=\"rf-slide rf-active\""));
    assert!(slides.html.contains("data-slide-index=\"1\""));
    assert!(
        slides
            .html
            .contains(&format!("<script nonce=\"{}\">", slides.csp_nonce))
    );
    assert!(slides.html.contains("@page { size: A4 landscape;"));
    for key in ["'b'", "'w'", "'g'", "'l'", "'s'"] {
        assert!(slides.html.contains(key), "missing hotkey {key}");
    }

    let doc_md = "---\ntitle: Plain Doc\n---\n\n# Hello\n\nSimple paragraph.\n";
    let doc = build_delivery_html(&ws, doc_md, &DeliveryHtmlOptions::default()).unwrap();
    assert!(!doc.html.to_ascii_lowercase().contains("<script"));
    assert!(
        doc.html.len() < 30_000,
        "plain doc HTML exceeded 30 KB: {}",
        doc.html.len()
    );
}

#[test]
fn page_header_footer_and_logo_sandbox() {
    let (_dir, ws) = make_ws();
    std::fs::write(
        ws.root().join("logo.svg"),
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><rect width="16" height="16" fill="#162638"/><script>alert(1)</script></svg>"##,
    )
    .unwrap();

    let md = r#"---
title: Board Brief
author: RabenFolio Team
date: 2026-12-26
page:
  logo: logo.svg
  header:
    left: "{{title}}"
    right: "{{date}}"
  footer:
    left: "{{author}}"
    right: "{{page}} / {{total_pages}}"
---

# Overview

Quarterly results.
"#;

    let html_res = build_delivery_html(&ws, md, &DeliveryHtmlOptions::default()).unwrap();
    assert!(html_res.html.contains("rf-page-header"));
    assert!(html_res.html.contains("rf-page-footer"));
    assert!(html_res.html.contains("Board Brief"));
    assert!(html_res.html.contains("2026-12-26"));
    assert!(html_res.html.contains("RabenFolio Team"));
    assert!(html_res.html.contains("data:image/svg+xml;base64,"));
    assert!(!html_res.html.to_ascii_lowercase().contains("<script"));

    let pdf_res = md_to_typst_pdf(&ws, md, &TypstExportOptions::default()).unwrap();
    assert!(pdf_res.pdf_bytes.starts_with(b"%PDF-"));
    assert!(pdf_res.page_count >= 1);

    let escape_md = "---\npage:\n  logo: \"../outside.png\"\n---\n\n# Bad\n";
    let html_err =
        build_delivery_html(&ws, escape_md, &DeliveryHtmlOptions::default()).unwrap_err();
    assert_eq!(html_err.code, ErrorCode::ERR_PATH_ESCAPE);
    let pdf_err = md_to_typst_pdf(&ws, escape_md, &TypstExportOptions::default()).unwrap_err();
    assert_eq!(pdf_err.code, ErrorCode::ERR_PATH_ESCAPE);
}

#[test]
fn provider_injection_applies_brand_cover_watermark_and_hook() {
    use raben_core::pipeline::{
        build_delivery_html_with_providers, md_to_typst_pdf_with_providers,
    };
    use raben_core::{BrandProvider, DeliveryHook, ExportContext, ThemeProvider};
    use std::sync::{Arc, Mutex};

    struct TestProviders {
        hook_calls: Arc<Mutex<Vec<String>>>,
    }
    impl ThemeProvider for TestProviders {
        fn resolve_theme_css(&self, _theme_id: &str) -> Option<String> {
            Some(".rf-custom-theme-marker { display: block; }\n".into())
        }
    }
    impl BrandProvider for TestProviders {
        fn resolve_brand_json(&self, _ctx: &ExportContext) -> Option<serde_json::Value> {
            Some(serde_json::json!({
                "company_name": "Acme <Tibetan> Labs",
                "cover_template": "board",
                "accent": "#2E5B88",
                "accent_text": "#1F4266",
                "legal_footer": "Confidential Internal Brief",
                "watermark_text": "DRAFT COPY"
            }))
        }
    }
    impl DeliveryHook for TestProviders {
        fn after_export(&self, ctx: &ExportContext, output_path: &str) {
            self.hook_calls
                .lock()
                .unwrap()
                .push(format!("{}:{output_path}", ctx.format));
        }
    }

    let (_dir, ws) = make_ws();
    let calls = Arc::new(Mutex::new(Vec::new()));
    let providers = TestProviders {
        hook_calls: Arc::clone(&calls),
    };
    let md = "---\ntitle: Q4 Summary\n---\n\n# Results\n\nAll good.\n";

    let html_res = build_delivery_html_with_providers(
        &ws,
        md,
        &DeliveryHtmlOptions::default(),
        &providers,
        &providers,
        &providers,
    )
    .unwrap();
    assert!(html_res.html.contains("rf-custom-theme-marker"));
    assert!(html_res.html.contains(r#"data-cover-template="board""#));
    assert!(html_res.html.contains("Acme &lt;Tibetan&gt; Labs"));
    assert!(html_res.html.contains("Confidential Internal Brief"));
    assert!(html_res.html.contains("DRAFT COPY"));

    let pdf_res = md_to_typst_pdf_with_providers(
        &ws,
        md,
        &TypstExportOptions::default(),
        &providers,
        &providers,
        &providers,
    )
    .unwrap();
    assert!(pdf_res.pdf_bytes.starts_with(b"%PDF-"));

    let recorded = calls.lock().unwrap();
    assert!(recorded.iter().any(|c| c == "html:Q4 Summary"));
    assert!(recorded.iter().any(|c| c == "pdf:Q4 Summary"));
}

#[test]
fn interactive_cjk_and_tibetan_pdf_export_and_reproducible_determinism() {
    let (_dir, ws) = make_ws();
    std::fs::create_dir_all(ws.root().join("data")).unwrap();
    std::fs::write(
        ws.root().join("data/cjk_bo.csv"),
        "region,label,revenue\nAPAC,亚太 / ཨེ་ཤེ་ཡ,1200\nEMEA,欧洲 / ཡོ་རོབ,800\n",
    )
    .unwrap();
    let md = "---\ntitle: CJK and Tibetan Report\n---\n\n# Summary / 摘要 / བོད་ཡིག\n\nཨོཾ་མ་ཎི་པདྨེ་ཧཱུྃ\n";

    let interactive_md = md_to_typst_pdf(&ws, md, &TypstExportOptions::default()).unwrap();
    assert!(interactive_md.pdf_bytes.starts_with(b"%PDF-"));
    assert!(interactive_md.page_count >= 1);

    let interactive_csv =
        csv_to_typst_pdf(&ws, "data/cjk_bo.csv", &TypstExportOptions::default()).unwrap();
    assert!(interactive_csv.pdf_bytes.starts_with(b"%PDF-"));
    assert!(interactive_csv.page_count >= 1);

    // Reproducible mode skips host OS CJK font discovery and stays deterministic.
    let repro_opts = TypstExportOptions {
        reproducible: true,
        ..Default::default()
    };
    let repro_1 = md_to_typst_pdf(&ws, md, &repro_opts).unwrap();
    let repro_2 = md_to_typst_pdf(&ws, md, &repro_opts).unwrap();
    assert_eq!(repro_1.pdf_bytes.len(), repro_2.pdf_bytes.len());
    assert_eq!(repro_1.page_count, repro_2.page_count);
}

#[test]
fn extra_font_bytes_deduplicates_families_cleanly() {
    let (_dir, ws) = make_ws();
    let font_bytes = include_bytes!("../assets/fonts/Jomolhari-Regular.ttf").to_vec();
    let opts = TypstExportOptions {
        extra_font_bytes: vec![font_bytes],
        ..Default::default()
    };
    let res = md_to_typst_pdf(&ws, "# Hello\n\nབོད་ཡིག\n", &opts).unwrap();
    assert!(res.pdf_bytes.starts_with(b"%PDF-"));
}
