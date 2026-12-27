use s3_typst::md_to_typst::{ConvertOptions, convert_markdown_to_typst};
use s3_typst::world::{SandboxLimits, compile_typst_to_pdf};
use std::path::Path;
use std::time::Instant;

fn load_font_if_exists(path: &str) -> Option<Vec<u8>> {
    std::fs::read(path).ok()
}

fn main() {
    let out_dir = Path::new("spikes/s3-typst/target/samples");
    std::fs::create_dir_all(out_dir).expect("create sample output dir");

    let noto_tib = load_font_if_exists("spikes/fixtures/fonts/NotoSerifTibetan-Regular.ttf")
        .expect("NotoSerifTibetan-Regular.ttf present");
    let jomolhari = load_font_if_exists("spikes/fixtures/fonts/Jomolhari-Regular.ttf")
        .expect("Jomolhari-Regular.ttf present");
    let cjk = load_font_if_exists("/System/Library/Fonts/Hiragino Sans GB.ttc")
        .or_else(|| load_font_if_exists("/System/Library/Fonts/STHeiti Light.ttc"));

    let mut report_fonts = vec![noto_tib.clone()];
    if let Some(ref c) = cjk {
        report_fonts.push(c.clone());
    }

    // 1. Trilingual sample-report.md (200 display formulas, Mermaid, landscape, escaping)
    let sample_md =
        std::fs::read_to_string("spikes/fixtures/sample-report.md").expect("read sample-report.md");
    let convert_opts = ConvertOptions {
        font_families: vec![
            "Libertinus Serif".to_owned(),
            "Noto Serif Tibetan".to_owned(),
            "Hiragino Sans GB".to_owned(),
            "STHeiti".to_owned(),
        ],
        font_bytes_for_math_check: report_fonts.clone(),
        verify_math_with_typst: true,
        strict: false,
    };
    let converted = convert_markdown_to_typst(&sample_md, &convert_opts);
    std::fs::write(out_dir.join("sample-report.typ"), &converted.typst_markup)
        .expect("write sample-report.typ");

    let mut times_ms = Vec::with_capacity(3);
    let mut last_pdf = None;
    for _ in 0..3 {
        let t0 = Instant::now();
        let pdf = compile_typst_to_pdf(
            Path::new("spikes/fixtures"),
            &converted.typst_markup,
            &report_fonts,
            &SandboxLimits::default(),
        )
        .expect("compile sample-report.md");
        times_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
        last_pdf = Some(pdf);
    }
    times_ms.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let sample_pdf = last_pdf.unwrap();
    std::fs::write(out_dir.join("sample-report.pdf"), &sample_pdf.pdf_bytes)
        .expect("write sample-report.pdf");

    // 2. Tibetan corpus comparison: Noto Serif Tibetan vs Jomolhari
    let tib_md = std::fs::read_to_string("spikes/fixtures/tibetan-corpus.md")
        .expect("read tibetan-corpus.md");
    let mut tib_results = serde_json::Map::new();
    for (label, family, font_bytes) in [
        ("noto_serif_tibetan", "Noto Serif Tibetan", noto_tib.clone()),
        ("jomolhari", "Jomolhari", jomolhari.clone()),
    ] {
        let mut fonts = vec![font_bytes];
        if let Some(ref c) = cjk {
            fonts.push(c.clone());
        }
        let opts = ConvertOptions {
            font_families: vec![
                family.to_owned(),
                "Libertinus Serif".to_owned(),
                "Hiragino Sans GB".to_owned(),
            ],
            font_bytes_for_math_check: Vec::new(),
            verify_math_with_typst: false,
            strict: false,
        };
        let conv = convert_markdown_to_typst(&tib_md, &opts);
        let pdf = compile_typst_to_pdf(
            Path::new("spikes/fixtures"),
            &conv.typst_markup,
            &fonts,
            &SandboxLimits::default(),
        )
        .unwrap_or_else(|e| panic!("compile tibetan-corpus ({label}) failed: {e}"));
        let pdf_path = out_dir.join(format!("tibetan-{label}.pdf"));
        std::fs::write(&pdf_path, &pdf.pdf_bytes).expect("write tibetan pdf");
        tib_results.insert(
            label.to_owned(),
            serde_json::json!({
                "pdf_path": pdf_path.to_string_lossy(),
                "pages": pdf.page_count,
                "bytes": pdf.pdf_bytes.len(),
                "elapsed_ms": pdf.elapsed_ms,
                "slugs_sample": conv.heading_slugs.iter().take(4).collect::<Vec<_>>(),
            }),
        );
    }

    let rate = if converted.display_formulas_total == 0 {
        0.0
    } else {
        (converted.display_formulas_compiled as f64) / (converted.display_formulas_total as f64)
            * 100.0
    };

    println!(
        "{}",
        serde_json::to_string_pretty(&serde_json::json!({
            "sample_report": {
                "pages": sample_pdf.page_count,
                "pdf_bytes": sample_pdf.pdf_bytes.len(),
                "runs_ms": times_ms,
                "median_ms": times_ms[1],
                "display_formulas_total": converted.display_formulas_total,
                "display_formulas_compiled": converted.display_formulas_compiled,
                "formula_direct_rate_pct": rate,
                "failed_formulas": converted.failed_formulas,
                "mermaid_blocks": converted.mermaid_blocks,
                "landscape_sections": converted.landscape_sections,
                "warnings_count": converted.warnings.len(),
            },
            "tibetan_samples": tib_results,
        }))
        .unwrap()
    );
}
