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

## Math and code faces: the KaTeX fonts (ADR-0049)

| Typeface | Files | Source | Version | Licence | Copyright |
| --- | --- | --- | --- | --- | --- |
| KaTeX fonts (Computer Modern shapes) | `fonts/katex/KaTeX_{Main-Regular,Main-Bold,Main-Italic,Math-Italic,Math-BoldItalic,AMS-Regular,Size1-Regular,Size2-Regular,Size3-Regular,Size4-Regular,Caligraphic-Regular,Fraktur-Regular,SansSerif-Regular,Typewriter-Regular}.ttf` (TrueType outlines) | npm package `katex` (`https://registry.npmjs.org/katex/-/katex-0.19.1.tgz`, `dist/fonts/`) | 0.19.1 (fonts "Version 1.1") | SIL Open Font License 1.1 (`fonts/katex/OFL-KaTeX.md`: the notice from the fonts' own name tables, and the licence text) | Copyright (c) 2009-2010 Design Science, Inc.; Copyright (c) 2014-2018 Khan Academy |

SHA-256 of the files as bundled (unmodified; checked by `font::tests::math_fonts_are_the_recorded_files_and_cover_math`):

```
24da5a599eb2fcede2e270b99a6ff48bca816beecc95feeb84e8cccbd1bb34fd  katex-0.19.1.tgz (the package)
d0332f52868370fd83ae7fa46470f90c8f2eab2fcf12bc4f88080b340c95a830  KaTeX_Main-Regular.ttf
138ac28d1663b3037e9c5f52371fa5c63d8324f4a38d22cd573e6ea3a3fd0cf8  KaTeX_Main-Bold.ttf
0d85ae7cc30f23790a7f1a58c4a112fdca8aae769b6ba11429af1d98b1b6cb3a  KaTeX_Main-Italic.ttf
08ce98e51b04d58945a301e639e02b6998af29fdfd61a7b8afdd07bbfc479d4a  KaTeX_Math-Italic.ttf
f9377ab0271cda59af24bcffbd46a4d0c8a3572ffafdbb38de2ad5ea7b0d5ee5  KaTeX_Math-BoldItalic.ttf
68534840bcfdd2bffb6f0e8deb48684dd01e7f04ea2813267577afb906de1d13  KaTeX_AMS-Regular.ttf
95b6d2f1a50173bfedb8c63e1d1c99b10427d0a4df4201cb44513b226951a22b  KaTeX_Size1-Regular.ttf
a6b2099fb555c60e3a0db3a08842ebf1d732c6eb4e4bf44913613bed4fc4e39b  KaTeX_Size2-Regular.ttf
500e04d54f0d51666332c9d2089aa803be22aa878eca539e59fa53c6e522b082  KaTeX_Size3-Regular.ttf
c647367d1dd4e162468717d020e1fc0f1dc5c26ebfdffbe55261713bf88c5877  KaTeX_Size4-Regular.ttf
ed0b74372feefcbb9c0666b2e210da37b7e49fa7fbbf3eeb11db5f693dacfbb7  KaTeX_Caligraphic-Regular.ttf
1e6f9579e90e2cac37f8f60a597c436e075c114385652b7cbeb0dec0421291b3  KaTeX_Fraktur-Regular.ttf
f36ea897e19f4a2e571d1e900e4e3710e438deb05a842486045ba0a3e616a4ad  KaTeX_SansSerif-Regular.ttf
f01f3e87d9c6a61c0c081ceb577abd864eb00a612f7ac1620dd6915fad2ef5aa  KaTeX_Typewriter-Regular.ttf
```

The editor uses the same fonts through the `katex` package (code MIT, fonts OFL 1.1); code
highlighting uses `prismjs` 1.30.0 (MIT) for its tokenizer only.

## Hyphenation patterns (ADR-0076)

The PDF export hyphenates with Frank Liang's algorithm and three pattern files of the
[hyph-utf8](https://www.hyphenation.org/tex) package, compiled into the application from
`crates/export/hyph/` and bundled **unmodified**, with their headers (copyright, licence, authors)
intact. Nothing is fetched at runtime. Source: `https://github.com/hyphenation/tex-hyphen`,
`hyph-utf8/tex/generic/hyph-utf8/patterns/tex/`, commit `5684c0f51c0b81133db2efbe60a408b4155a3ff5`
(fetched 2026-12-05). Each file carries its own licence; each was checked before it was bundled:

| File | Language | Version | Licence (from the file's header) | Copyright | MIT-compatible |
| --- | --- | --- | --- | --- | --- |
| `hyph-en-us.tex` | English, American spelling | 2005-05-30 (ushyphmax: Knuth's and Liang's `hyphen.tex` patterns plus Kuiken's additions) | "Copying and distribution of this file, with or without modification, are permitted in any medium without royalty provided the copyright notice and this notice are preserved." (the FSF all-permissive licence, SPDX `FSFAP`) | Copyright (C) 1990, 2004, 2005 Gerard D.C. Kuiken | Yes: permissive; the only condition is keeping the notice, which the unmodified file does |
| `hyph-en-gb.tex` | English, British spelling | 1.0a (2005) | MIT (full text in the file) | Copyright (C) 1992, 1996, 2005, 2016 Dominik Wujastyk, Graham Toal | Yes |
| `hyph-es.tex` | Spanish | 5.0 (2019-09-24) | MIT/X11 (full text in the file) | Copyright (C) 1993, 1997 Javier Bezos, 2001-2019 Javier Bezos, CervanTeX | Yes |

Only these three are bundled. Any further language needs its own file's licence checked and
recorded here first (hyph-utf8 files carry individual licences, from MIT to the LaTeX Project
Public Licence). A paper in a language without bundled patterns is not hyphenated in the PDF, and
Folio says so in Layout › Hyphenation. The British patterns were made from a word list owned by
Oxford University Press; that list is not part of the file and is not distributed (the patterns
themselves are MIT, as their header says).

SHA-256 of the files as bundled (checked by `hyphen::tests::the_bundled_files_are_the_recorded_ones`):

```
f4ffcd96c5cbc886bdad23f95dcae8edc3cd3620eae62f7946eceda97c4e68f8  hyph-en-us.tex
e95bb4ab350f620c41c231c4785d7bdb4f91949d3e631b30e08b3ead3c340a52  hyph-en-gb.tex
6a2e5f39a991a23d1cd8a23dbd0f6fe96a9f07561a6695f4f3320f47030e236c  hyph-es.tex
```
