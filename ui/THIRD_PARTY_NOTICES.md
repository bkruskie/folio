# Third-party notices: interface fonts

Folio's interface ships these typefaces inside the application (no network request at
runtime). Each comes from its `@fontsource` npm package, whose `LICENSE` file carries the full
licence text and is the authority; the versions below are the ones in `package-lock.json`.

All five are licensed under the SIL Open Font License, Version 1.1 (OFL-1.1),
https://openfontlicense.org.

| Typeface | Package | Version | Copyright | Used for |
| --- | --- | --- | --- | --- |
| IBM Plex Sans | `@fontsource/ibm-plex-sans` | 5.2.8 | Copyright 2019 IBM Corp. All rights reserved. | Interface text |
| IBM Plex Mono | `@fontsource/ibm-plex-mono` | 5.2.7 | Copyright 2017 IBM Corp. All rights reserved. | Code and identifiers |
| Saira Stencil One | `@fontsource/saira-stencil-one` | 5.3.0 | Copyright 2019 The Saira Stencil Project Authors (https://github.com/Omnibus-Type/Saira) | Equipment labels (stencilled lettering) |
| Atkinson Hyperlegible | `@fontsource/atkinson-hyperlegible` | 5.2.8 | Copyright 2020 Braille Institute of America, Inc. | Settings › Accessibility: the easier-to-read typeface (optional) |
| Share Tech Mono | `@fontsource/share-tech-mono` | 5.3.0 | Copyright (c) 2012, Carrois Type Design, Ralph du Carrois (www.carrois.com post@carrois.com), with Reserved Font Name 'Share' | Equipment readouts |

The fonts are used unmodified. Under the OFL they may be bundled and redistributed with
software provided the copyright notice and licence accompany them; the packages' `LICENSE`
files are kept with the dependencies, and this file records them for the repository.

The rail icons in `src/app/railIcons.tsx` are original drawings made for Folio.

## Icons

Folio's interface icons are Lucide (`lucide-react` 0.548.0, https://lucide.dev), imported one
icon at a time so only the icons used are bundled. Lucide is licensed under the ISC License:

> Copyright (c) for portions of Lucide are held by Cole Bemis 2013-2023 as part of Feather (MIT).
> All other copyright (c) for Lucide are held by Lucide Contributors 2025.
>
> Permission to use, copy, modify, and/or distribute this software for any purpose with or
> without fee is hereby granted, provided that the above copyright notice and this permission
> notice appear in all copies.
>
> THE SOFTWARE IS PROVIDED "AS IS" AND THE AUTHOR DISCLAIMS ALL WARRANTIES WITH REGARD TO THIS
> SOFTWARE INCLUDING ALL IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS. IN NO EVENT SHALL THE
> AUTHOR BE LIABLE FOR ANY SPECIAL, DIRECT, INDIRECT, OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES
> WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS, WHETHER IN AN ACTION OF CONTRACT,
> NEGLIGENCE OR OTHER TORTIOUS ACTION, ARISING OUT OF OR IN CONNECTION WITH THE USE OR
> PERFORMANCE OF THIS SOFTWARE.

The package's `LICENSE` file carries the full text and is the authority. The icons are used
unmodified.

## Editor libraries

The paper editor uses TipTap (3.35.1: `@tiptap/core`, `@tiptap/react`, `@tiptap/pm`,
`@tiptap/starter-kit`, `@tiptap/extension-table`, `@tiptap/extensions`) and the ProseMirror
packages they depend on. All are MIT-licensed (one transitive helper is BSD-2-Clause); no TipTap
Pro or paid extension is used. Each package's `LICENSE` file carries the full text.
