# wolf-core/src/markdown

The stylesheets and font payloads that [`markdown.rs`](../markdown.rs) compiles into the head of every preview page, in one `<style>` block in the order `preview_head`'s doc gives. `base.css` holds the faces, the structure and the marker rule. Its vertical arithmetic belongs to the [stylesheet spec](../../../../specs/markdown-stylesheet.md), which also bans markup in every embedded sheet ([No markup](../../../../specs/markdown-stylesheet.md#no-markup)). `math.css` styles pulldown-latex's MathML output.

`themes/default.css` is the CSS of `PreviewTheme::Default`. It holds a dark palette and a `prefers-color-scheme: light` one, so the document follows its host web view's light or dark preference, which each front-end sets from the app's resolved appearance ([Theming](../../../../specs/architecture.md#theming)). `assets/` holds the preview's faces, raw and as base64 sidecars, beside their licence texts, which [`licenses.rs`](../licenses.rs) compiles in.

The module's own decisions are in [`../README.md`](../README.md#preview). The rationale for the decisions below, and the residuals the grid accepts, are in [the decisions of `src/markdown/`](../../../../notes/crates-wolf-core-src-markdown-decisions.md).

## Decisions

- A theme declares colours only, and structure stays in `base.css`, which a theme follows in the cascade.
- `PreviewTheme::Default` is the one theme that ships, though `PreviewTheme` and `theme_css` are structured for more, with a config key as the intended selector.
- `.wolf-src` is a zero-size inline box with zero `font-size` and `line-height`, and it is `visibility: hidden`, never `display: none` ([why](../../../../notes/crates-wolf-core-src-markdown-decisions.md#the-marker-rule)).
- `math.css` is pulldown-latex's `styles.css` with the changes `MATH_CSS`'s doc lists, and a re-sync from upstream keeps them ([why](../../../../notes/crates-wolf-core-src-markdown-decisions.md#the-math-stylesheet)).
- Each face is committed raw, beside a `.woff2.b64` sidecar of one line with no trailing newline, which `TEXT_FONT_FACES` and `MATH_FONT_FACE` fold in with `concat!` and `include_str!`. Regenerate a sidecar with `base64 -i f.woff2 | tr -d '\n' > f.woff2.b64` ([why](../../../../notes/crates-wolf-core-src-markdown-decisions.md#the-font-sidecars)).
- The text faces are Adobe's Source Serif 4, Source Sans 3 and Source Code Pro, each vendored whole, upright and italic, and used as [Faces](../../../../specs/markdown-stylesheet.md#faces) says ([why](../../../../notes/crates-wolf-core-src-markdown-decisions.md#the-text-faces)).
- `markdown.rs`, never a selector, decides which paragraphs the [paragraph rule](../../../../specs/markdown-stylesheet.md#paragraphs) and the [scene breaks](../../../../specs/markdown-stylesheet.md#scene-breaks) reach, and opens each with the classes `base.css` styles ([why](../../../../notes/crates-wolf-core-src-markdown-decisions.md#the-paragraph-classes)).
- Vertical values are literal px, never `calc()` over `--wolf-baseline` and never `rem`, and `line-height` is a length, never a unitless ratio ([why](../../../../notes/crates-wolf-core-src-markdown-decisions.md#literal-px-values)).
- The [edge rules](../../../../specs/markdown-stylesheet.md#edge-rules) keep each selector in its own rule, each unbounded in the anchor run it skips, and no fix to them comes from the `.wolf-src` side ([why](../../../../notes/crates-wolf-core-src-markdown-decisions.md#the-edge-selectors)).
