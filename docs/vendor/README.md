# Vendored Front-End Dependencies (Design Prototypes Only)

| File | Purpose | License |
|---|---|---|
| `tailwindcss-play.min.js` | Tailwind CSS in-browser JIT (Play CDN build), vendored so the HTML prototypes [`desktop-ui-preview.html`](../prototypes/desktop-ui-preview.html) and [`architecture-diagram.html`](../prototypes/architecture-diagram.html) open fully **offline**, honoring the product's “zero runtime CDN” principle. | MIT (Tailwind Labs) |

> These files are only used by design-review prototypes under [`docs/prototypes/`](../prototypes/). The production desktop app uses Tailwind v4 at build time (no runtime JIT) per [`03-pipeline-i18n-shipping-contract.md` §3.1](../contracts/03-pipeline-i18n-shipping-contract.md).
