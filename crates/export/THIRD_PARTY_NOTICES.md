# Third-party notices: the PDF typefaces

Folio's PDF export embeds (as subsets) the typefaces below, compiled into the application from
`crates/export/fonts/`. Nothing is fetched at runtime.

| Typeface | Files | Source | Version | Licence | Copyright |
| --- | --- | --- | --- | --- | --- |
| Source Serif 4 | `SourceSerif4-Regular.ttf`, `SourceSerif4-It.ttf`, `SourceSerif4-Bold.ttf`, `SourceSerif4-BoldIt.ttf` (the `TTF/` TrueType-outline builds) | npm package `source-serif` (Adobe's release, `https://registry.npmjs.org/source-serif/-/source-serif-4.5.1.tgz`) | 4.5.1 | SIL Open Font License 1.1 (`fonts/OFL-SourceSerif4.md`, copied unchanged from the package's `LICENSE.md`) | Copyright 2014–2023 Adobe (http://www.adobe.com/), with Reserved Font Name 'Source'. |
| Liberation Serif, Sans and Mono (the faces with the metrics of Times New Roman, Arial and Courier New, used for those choices) | `LiberationSerif-*.ttf`, `LiberationSans-*.ttf`, `LiberationMono-*.ttf` (Regular, Bold, Italic, BoldItalic) | Debian package `fonts-liberation2` (upstream https://github.com/liberationfonts) | 2.1.5 | SIL Open Font License 1.1 (`fonts/OFL-Liberation.md`, from the package's copyright file) | Digitized data copyright (c) 2010 Google Corporation with Reserved Font Arimo, Tinos and Cousine; Copyright (c) 2012 Red Hat, Inc. with Reserved Font Name Liberation. |

SHA-256 of the files as bundled (unmodified from the package):

```
19a448df98f4aa777de3452b0a1e29aa7ffe29252fe552c8a2d2531702d80746  source-serif-4.5.1.tgz (the package)
e5a4ee6a3d87bb9024796be390c6771e2a0eb1883dae25effaf57ca01668e24b  SourceSerif4-Regular.ttf
9d2950a8f1da66e21502c35d646a1d2148e79f9ea43fd2158cf02f5232e7f430  SourceSerif4-It.ttf
7cf4f4e1ad74f45058d5bc61716b82560442fbdcd9d3654d2dea96bf6c683d86  SourceSerif4-Bold.ttf
7b215b37f8873f5579f3f8d2ded3ca7c588e2f435cd996605ebfc5befe2cd5eb  SourceSerif4-BoldIt.ttf
626655e94dd82f3f42549daf995c921b0915fa8ab1f4b839559e8892ea41d240  LiberationMono-Bold.ttf
15eb161953e3ecc7fc05a3fec8a59e0f4e0a54a4e375736adf8e98d65981f813  LiberationMono-BoldItalic.ttf
a71b2c25c89da05cf0e7c4dbba8d473fdead0b181ae56165217747d2c1f39215  LiberationMono-Italic.ttf
395fa5ab8d40c8eba390ced528744ea75a7f69aabf3e68b6f925ca0e39a27370  LiberationMono-Regular.ttf
3973aa5054fb467dd5627245d3dc82e37bf16fe075756156a570455871351582  LiberationSans-Bold.ttf
c80fa7f2ffa0e01d4d8dcd6a6d1e43eda665222d1b4db597dde1174c456006cf  LiberationSans-BoldItalic.ttf
830c5fa600505fb4c1a271b4271c53c44bae43f492b2a240d0e98a3a7a380121  LiberationSans-Italic.ttf
4659bc0c58c5028dd488ec928d41d9265db43d9b669fc14ca8b0832daca7b144  LiberationSans-Regular.ttf
9e66c25e20868756bf12eb24a520a4552727c9cd108f577f7ae33e3c0110e39c  LiberationSerif-Bold.ttf
379010e87421a883f7bbfa7936d23dfe0257a54ce850819b74556e9f2c615a8a  LiberationSerif-BoldItalic.ttf
eaeaf7f2b12544ecde64290c1fa7ec403ff70fd58b313637b265400b20249242  LiberationSerif-Italic.ttf
705903ae1382f0150f115d6f10a30f5b2f3d6ade649c474afe6366c39174fb65  LiberationSerif-Regular.ttf
```

The fonts are bundled unmodified, with the licence beside them, as the OFL allows. A PDF that
Folio writes carries only the glyphs the paper uses, under the subset name
`XXXXXX+SourceSerif4-…` (or `XXXXXX+LiberationSerif-…` and so on); embedding a font in a document does not place the document under the
OFL (OFL FAQ), and the subset is not distributed as a font of its own.

Coverage: Latin (including Latin Extended and Vietnamese), Greek, Cyrillic, general punctuation,
arrows and common mathematical signs. Not covered: Chinese, Japanese, Korean, Arabic, Hebrew,
Indic and other scripts. Such characters print as an empty box in the PDF but keep their own code
with a Unicode mapping, so they are still searched, copied and read aloud correctly; the Word and
web exports leave them to the reader's fonts.
