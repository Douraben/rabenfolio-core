use s3_typst::md_to_typst::{
    ConvertOptions, WarningCode, convert_markdown_to_typst, tibetan_safe_slug,
};
use s3_typst::world::{ERR_TYPST_SANDBOX_VIOLATION, SandboxLimits, compile_typst_to_pdf};
use std::path::Path;
use std::process::Command;
use unicode_normalization::UnicodeNormalization;

fn load_tib_font() -> Vec<u8> {
    std::fs::read("../fixtures/fonts/NotoSerifTibetan-Regular.ttf")
        .expect("NotoSerifTibetan-Regular.ttf exists")
}

#[test]
fn blocks_parent_dir_read_and_escaping_symlink() {
    let dir = std::env::temp_dir().join(format!("raben-s3-sandbox-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    // 1. Direct parent traversal `#read("../../etc/passwd")`
    let err = compile_typst_to_pdf(
        &dir,
        r#"#read("../../etc/passwd")"#,
        &[],
        &SandboxLimits::default(),
    )
    .unwrap_err();
    assert_eq!(err.code, ERR_TYPST_SANDBOX_VIOLATION);
    assert!(
        err.message.to_lowercase().contains("escape")
            || err.message.to_lowercase().contains("traversal")
            || err.message.to_lowercase().contains("denied"),
        "unexpected message: {err}"
    );

    // 2. Symlink pointing outside workspace root
    #[cfg(unix)]
    {
        let link_path = dir.join("evil-link.txt");
        std::os::unix::fs::symlink("/etc/hosts", &link_path).unwrap();
        let err2 = compile_typst_to_pdf(
            &dir,
            r#"#read("evil-link.txt")"#,
            &[],
            &SandboxLimits::default(),
        )
        .unwrap_err();
        assert_eq!(err2.code, ERR_TYPST_SANDBOX_VIOLATION);
        assert!(
            err2.message.to_lowercase().contains("escape")
                || err2.message.to_lowercase().contains("sandbox")
                || err2.message.to_lowercase().contains("denied"),
            "unexpected symlink message: {err2}"
        );
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn enforces_max_pages_and_timeout_limits() {
    let dir = std::env::temp_dir().join(format!("raben-s3-limits-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();

    let five_pages = "p1\n#pagebreak()\np2\n#pagebreak()\np3\n#pagebreak()\np4\n#pagebreak()\np5\n";
    let err = compile_typst_to_pdf(
        &dir,
        five_pages,
        &[],
        &SandboxLimits {
            timeout_ms: 10_000,
            max_pages: 2,
        },
    )
    .unwrap_err();
    assert_eq!(err.code, ERR_TYPST_SANDBOX_VIOLATION);
    assert!(err.message.contains("max_pages"), "err={err}");

    // Check timeout guardrail with a heavy loop and tight timeout_ms.
    let heavy_loop = "#for i in range(50000) [x #i]\n";
    let err_timeout = compile_typst_to_pdf(
        &dir,
        heavy_loop,
        &[],
        &SandboxLimits {
            timeout_ms: 1,
            max_pages: 10_000,
        },
    )
    .unwrap_err();
    assert_eq!(err_timeout.code, ERR_TYPST_SANDBOX_VIOLATION);
    assert!(
        err_timeout.message.contains("timeout"),
        "expected timeout message, got: {err_timeout}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn escapes_untrusted_typst_directives_in_markdown() {
    let md = r#"# Escaping Test

| Case | Payload |
| --- | --- |
| Read | `#read("../../etc/passwd")` |
| Import | #import "evil.typ": * @foo $bar \ <baz> |
"#;
    let conv = convert_markdown_to_typst(md, &ConvertOptions::default());
    let dir = std::env::temp_dir().join(format!("raben-s3-escape-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let pdf = compile_typst_to_pdf(&dir, &conv.typst_markup, &[], &SandboxLimits::default())
        .expect("escaped payloads must compile cleanly as plain text");
    assert!(pdf.page_count >= 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn converts_sample_report_with_degradation_and_high_formula_rate() {
    let md = std::fs::read_to_string("../fixtures/sample-report.md").expect("read sample-report");
    let tib_font = load_tib_font();
    let conv = convert_markdown_to_typst(
        &md,
        &ConvertOptions {
            font_families: vec![
                "Libertinus Serif".to_owned(),
                "Noto Serif Tibetan".to_owned(),
            ],
            font_bytes_for_math_check: vec![tib_font.clone()],
            verify_math_with_typst: true,
            strict: false,
        },
    );

    assert_eq!(conv.display_formulas_total, 200);
    let rate = conv.display_formulas_compiled as f64 / conv.display_formulas_total as f64;
    assert!(
        rate >= 0.90,
        "expected >= 90% formula direct conversion, got {:.1}% (failed: {:?})",
        rate * 100.0,
        &conv.failed_formulas[..conv.failed_formulas.len().min(5)]
    );
    assert!(conv.landscape_sections >= 1);
    assert!(conv.mermaid_blocks >= 1);
    assert!(
        conv.warnings
            .iter()
            .any(|w| w.code == WarningCode::RawHtmlDegraded),
        "expected W_RAW_HTML_DEGRADED warning"
    );
    assert!(
        conv.warnings
            .iter()
            .any(|w| w.code == WarningCode::MermaidNotRendered),
        "expected W_MERMAID_NOT_RENDERED warning"
    );
    assert!(
        conv.strict_errors.is_empty(),
        "non-strict mode must not populate strict_errors"
    );

    // Verify strict: true surfaces blocking error codes for degraded HTML & Mermaid.
    let strict_conv = convert_markdown_to_typst(
        &md,
        &ConvertOptions {
            font_families: vec![
                "Libertinus Serif".to_owned(),
                "Noto Serif Tibetan".to_owned(),
            ],
            font_bytes_for_math_check: Vec::new(),
            verify_math_with_typst: false,
            strict: true,
        },
    );
    assert!(
        strict_conv
            .strict_errors
            .iter()
            .any(|e| e.contains("ERR_RAW_HTML_DEGRADED")),
        "expected ERR_RAW_HTML_DEGRADED in strict mode: {:?}",
        strict_conv.strict_errors
    );
    assert!(
        strict_conv
            .strict_errors
            .iter()
            .any(|e| e.contains("ERR_MERMAID_RENDERER_UNAVAILABLE")),
        "expected ERR_MERMAID_RENDERER_UNAVAILABLE in strict mode: {:?}",
        strict_conv.strict_errors
    );

    let pdf = compile_typst_to_pdf(
        Path::new("../fixtures"),
        &conv.typst_markup,
        &[tib_font],
        &SandboxLimits::default(),
    )
    .expect("compile full sample-report.md");
    assert!(
        pdf.page_count >= 5,
        "unexpected page count {}",
        pdf.page_count
    );
}

#[test]
fn preserves_tibetan_slug_marks_and_tounicode_extraction() {
    // 1. Slug retains \p{L}\p{M}\p{N} + tsheg (U+0F0B)
    let heading = "བསྐྱེད་རྫོགས་སྤྲུལ་སྐུའི་ཁ་བྱང་";
    let slug = tibetan_safe_slug(heading);
    assert!(slug.contains('\u{0F0B}'), "slug lost tsheg: {slug}");
    assert!(
        slug.contains('\u{0F7A}'),
        "slug lost combining vowel: {slug}"
    );

    // 2. Body non-NFC codepoints remain untouched on disk
    let tib_md =
        std::fs::read_to_string("../fixtures/tibetan-corpus.md").expect("read tibetan corpus");
    assert_ne!(
        tib_md,
        tib_md.nfc().collect::<String>(),
        "fixture must preserve non-NFC sequences"
    );

    // 3. Compile with Jomolhari-Regular.ttf and extract text via pdftotext to verify
    // strict verbatim ToUnicode fidelity (zero spurious spaces or duplicated marks).
    // (NotoSerifTibetan-Regular.ttf shows Poppler space-splitting after Tibetan vowels; documented in s3-report.md.)
    let jomolhari_font = std::fs::read("../fixtures/fonts/Jomolhari-Regular.ttf")
        .expect("Jomolhari-Regular.ttf exists");
    let conv = convert_markdown_to_typst(
        &tib_md,
        &ConvertOptions {
            font_families: vec!["Jomolhari".to_owned(), "Libertinus Serif".to_owned()],
            font_bytes_for_math_check: Vec::new(),
            verify_math_with_typst: false,
            strict: false,
        },
    );
    let pdf = compile_typst_to_pdf(
        Path::new("../fixtures"),
        &conv.typst_markup,
        &[jomolhari_font],
        &SandboxLimits::default(),
    )
    .expect("compile tibetan-corpus.md");

    let tmp_pdf = std::env::temp_dir().join(format!("raben-s3-tib-{}.pdf", std::process::id()));
    std::fs::write(&tmp_pdf, &pdf.pdf_bytes).unwrap();
    let output = Command::new("pdftotext")
        .args([tmp_pdf.to_str().unwrap(), "-"])
        .output()
        .expect("run pdftotext");
    let _ = std::fs::remove_file(&tmp_pdf);
    assert!(output.status.success(), "pdftotext failed");
    let extracted = String::from_utf8_lossy(&output.stdout);

    for token in ["བསྒྲུབས", "ཧཱུྃ", "ཨོཾ་མ་ཎི་པདྨེ་ཧཱུྃ", "སློབ་གྲྭ", "༢༠༢༦", "ལྷ་སའི་དཔེ་མཛོད"]
    {
        assert!(
            extracted.contains(token),
            "Jomolhari ToUnicode extraction missing exact verbatim Tibetan token '{token}'"
        );
    }
}
