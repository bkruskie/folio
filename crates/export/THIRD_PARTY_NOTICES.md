# Third-party notices: the PDF typeface

Folio's PDF export embeds (as subsets) the typeface below, compiled into the application from
`crates/export/fonts/`. Nothing is fetched at runtime.

| Typeface | Files | Source | Version | Licence | Copyright |
| --- | --- | --- | --- | --- | --- |
| Source Serif 4 | `SourceSerif4-Regular.ttf`, `SourceSerif4-It.ttf`, `SourceSerif4-Bold.ttf`, `SourceSerif4-BoldIt.ttf` (the `TTF/` TrueType-outline builds) | npm package `source-serif` (Adobe's release, `https://registry.npmjs.org/source-serif/-/source-serif-4.5.1.tgz`) | 4.5.1 | SIL Open Font License 1.1 (`fonts/OFL-SourceSerif4.md`, copied unchanged from the package's `LICENSE.md`) | Copyright 2014–2023 Adobe (http://www.adobe.com/), with Reserved Font Name 'Source'. |

SHA-256 of the files as bundled (unmodified from the package):

```
19a448df98f4aa777de3452b0a1e29aa7ffe29252fe552c8a2d2531702d80746  source-serif-4.5.1.tgz (the package)
e5a4ee6a3d87bb9024796be390c6771e2a0eb1883dae25effaf57ca01668e24b  SourceSerif4-Regular.ttf
9d2950a8f1da66e21502c35d646a1d2148e79f9ea43fd2158cf02f5232e7f430  SourceSerif4-It.ttf
7cf4f4e1ad74f45058d5bc61716b82560442fbdcd9d3654d2dea96bf6c683d86  SourceSerif4-Bold.ttf
7b215b37f8873f5579f3f8d2ded3ca7c588e2f435cd996605ebfc5befe2cd5eb  SourceSerif4-BoldIt.ttf
```

The fonts are bundled unmodified, with the licence beside them, as the OFL allows. A PDF that
Folio writes carries only the glyphs the paper uses, under the subset name
`XXXXXX+SourceSerif4-…`; embedding a font in a document does not place the document under the
OFL (OFL FAQ), and the subset is not distributed as a font of its own.

Coverage: Latin (including Latin Extended and Vietnamese), Greek, Cyrillic, general punctuation,
arrows and common mathematical signs. Not covered: Chinese, Japanese, Korean, Arabic, Hebrew,
Indic and other scripts. Such characters print as an empty box in the PDF but keep their own code
with a Unicode mapping, so they are still searched, copied and read aloud correctly; the Word and
web exports leave them to the reader's fonts.
