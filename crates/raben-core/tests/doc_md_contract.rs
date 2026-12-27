use raben_core::doc_md::{
    MAX_SECTION_READ_BYTES, MdPatchMode, MdPatchRequest, md_apply_patch, md_get_outline,
    md_read_section, tibetan_safe_slug,
};
use raben_core::error::ErrorCode;

const SAMPLE_LF: &str = "\
---
title: Q4 Report
---

Intro paragraph before headings.

# བསྐྱེད་རྫོགས་དཔེ་མཚོན།

Tibetan body stays non-NFC: ཧཱུྃ.

## Revenue Breakdown

Q4 revenue reached 100M.

## Revenue Breakdown

Second occurrence of same heading.
";

#[test]
fn crlf_and_lf_produce_identical_section_sha_and_preserve_eol() {
    let sample_crlf = SAMPLE_LF.replace('\n', "\r\n");
    let out_lf = md_get_outline(SAMPLE_LF);
    let out_crlf = md_get_outline(&sample_crlf);

    assert_eq!(out_lf.sections.len(), out_crlf.sections.len());
    for (a, b) in out_lf.sections.iter().zip(out_crlf.sections.iter()) {
        assert_eq!(a.section_id, b.section_id);
        assert_eq!(a.section_sha, b.section_sha);
    }

    assert_eq!(out_lf.sections[0].section_id, "@frontmatter");
    assert_eq!(out_lf.sections[1].section_id, "@preamble");
    assert_eq!(out_lf.sections[3].section_id, "h2:revenue-breakdown#0");
    assert_eq!(out_lf.sections[4].section_id, "h2:revenue-breakdown#1");

    // Patching CRLF document preserves CRLF endings and Tibetan body text untouched.
    let target_sha = out_crlf.sections[3].section_sha.clone();
    let patched = md_apply_patch(
        &sample_crlf,
        &MdPatchRequest {
            section_id: "h2:revenue-breakdown#0".to_string(),
            mode: MdPatchMode::Replace,
            content: Some("## Revenue Breakdown\n\nQ4 revenue reached 120M.\n".to_string()),
            expected_section_sha: Some(target_sha),
        },
    )
    .unwrap();
    assert!(patched.updated_content.contains("\r\n"));
    assert!(patched.updated_content.contains("ཧཱུྃ"));
    assert!(!patched.outline_delta.is_empty());
    assert!(
        patched
            .outline_delta
            .iter()
            .any(|s| s.section_id == "h2:revenue-breakdown#0")
    );
}

#[test]
fn tibetan_slug_preserves_combining_marks_and_tsheg() {
    let slug = tibetan_safe_slug("བསྐྱེད་རྫོགས་དཔེ་མཚོན།");
    assert!(slug.contains('\u{0F0B}'), "tsheg must be preserved: {slug}");
    assert!(
        slug.contains('\u{0F7A}') || slug.contains('\u{0F7C}'),
        "Tibetan vowel marks must be preserved: {slug}"
    );
}

#[test]
fn section_conflict_and_64kb_read_truncation() {
    let err = md_apply_patch(
        SAMPLE_LF,
        &MdPatchRequest {
            section_id: "h2:revenue-breakdown#0".to_string(),
            mode: MdPatchMode::Replace,
            content: Some("## Revenue Breakdown\n\nNew\n".to_string()),
            expected_section_sha: Some("sha256:deadbeef".to_string()),
        },
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::ERR_SECTION_CONFLICT);

    let big = format!(
        "# Big Section\n\n{}",
        "a".repeat(MAX_SECTION_READ_BYTES + 1024)
    );
    let slice = md_read_section(&big, "h1:big-section#0", 0, 1_000_000).unwrap();
    assert_eq!(slice.content.len(), MAX_SECTION_READ_BYTES);
    assert!(slice.has_more);
}

#[test]
fn bare_cr_and_crlf_mix_never_panics_in_outline() {
    // Regression input discovered by `fuzz-nightly` (`md_section_locator`).
    for input in ["\r\r\n#", "\r#\rTitle\r\nBody", "\r\r\r# H1\n# H2"] {
        let out = md_get_outline(input);
        assert!(out.total_lines >= 1);
    }
}
