# OFL Tibetan (`bo`) Reference Fonts for Spike S3

This directory holds locally staged **SIL Open Font License 1.1 (`OFL-1.1`)** Tibetan fonts used during Phase 0 **Spike S3** (`ADR-0004` / `ADR-0012`) to compare sans-serif (`Noto Sans Tibetan`) vs. Uchen serif (`Noto Serif Tibetan`, `Jomolhari`, `DDC Uchen`) typography, deep vertical consonant stacks (`ཧཱུྃ`, `བསྒྲུབས`), tsheg (`་`) line breaking, and PDF `ToUnicode` text extraction fidelity.

Binary font files (`*.ttf`, `*.otf`) are **gitignored** (see repository root `.gitignore`) and must never be committed.

## Ubuntu 24.04 System Baseline (`apt`)

Ubuntu 24.04 `apt` does not ship `fonts-jomolhari`. Upstream Google Noto renamed/consolidated legacy `Noto Sans Tibetan` into `Noto Serif Tibetan`, so Ubuntu 24.04 `fonts-noto-core` ships `Noto Serif Tibetan` (Regular/Bold) and no standalone `Noto Sans Tibetan`. Spike S3's concrete comparison baseline is therefore `Noto Serif Tibetan` vs. `Jomolhari` / `DDC Uchen` (installed via `fonts-noto-core` and `fonts-ddc-uchen`):

```bash
sudo apt-get update && sudo apt-get install -y fonts-noto-core fonts-ddc-uchen
fc-cache -f
fc-list :lang=bo
```

## Pinned OFL `.ttf` Fixtures (Commit-Pinned & SHA-256 Verified)

| File | License | Size (bytes) | Source (Commit-Pinned) | SHA-256 |
| --- | --- | ---: | --- | --- |
| `NotoSerifTibetan-Regular.ttf` | OFL-1.1 | `613,292` | `notofonts/noto-fonts@404f9f1a7a3929c939cb566d249b9477f24d18cb` | `3dd3876c670008cef5e29a79392fc8874d9bb9e349fc54755b2861c050c0fd7c` |
| `Jomolhari-Regular.ttf` | OFL-1.1 | `2,260,860` | `google/fonts@636da261d0d2ef4ef9344ba15754e914d634a863` | `4507597ac6d8faad3908c06a4698167f8204a1101d38bf32b04582cc2d22e86c` |

### Download & Verify

Run from the repository root:

```bash
curl -fL -o spikes/fixtures/fonts/NotoSerifTibetan-Regular.ttf \
  "https://raw.githubusercontent.com/notofonts/noto-fonts/404f9f1a7a3929c939cb566d249b9477f24d18cb/hinted/ttf/NotoSerifTibetan/NotoSerifTibetan-Regular.ttf"

curl -fL -o spikes/fixtures/fonts/Jomolhari-Regular.ttf \
  "https://raw.githubusercontent.com/google/fonts/636da261d0d2ef4ef9344ba15754e914d634a863/ofl/jomolhari/Jomolhari-Regular.ttf"

sha256sum -c <<'EOF'
3dd3876c670008cef5e29a79392fc8874d9bb9e349fc54755b2861c050c0fd7c  spikes/fixtures/fonts/NotoSerifTibetan-Regular.ttf
4507597ac6d8faad3908c06a4698167f8204a1101d38bf32b04582cc2d22e86c  spikes/fixtures/fonts/Jomolhari-Regular.ttf
EOF
```

### Related Corpus Files

- [Tibetan Typography Corpus](../tibetan-corpus.md)
- [Trilingual Sample Report](../sample-report.md)
