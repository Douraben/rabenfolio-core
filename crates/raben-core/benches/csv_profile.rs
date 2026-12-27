use criterion::{Criterion, criterion_group, criterion_main};
use raben_core::sheet_csv::{AnalysisEngine, PolarsAnalysisEngine};
use raben_core::workspace::config::PrivacyConfig;

fn bench_csv_profile(c: &mut Criterion) {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("sample.csv");
    let mut csv = String::from("id,region,revenue\n");
    for i in 0..10_000 {
        csv.push_str(&format!("{i},APAC,{}.50\n", i * 3));
    }
    std::fs::write(&path, csv).expect("write csv");

    let engine = PolarsAnalysisEngine;
    let privacy = PrivacyConfig::default();
    c.bench_function("csv_profile_10k", |b| {
        b.iter(|| engine.profile(&path, "en", 5, &privacy).expect("profile"));
    });
}

criterion_group!(benches, bench_csv_profile);
criterion_main!(benches);
