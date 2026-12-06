// Prism's own grammars (MIT, bundled, offline) for the common languages of code blocks
// (ADR-0072): C, C++, Java, Rust, Go, TypeScript, MATLAB, Haskell, LaTeX, SQL, shell, JSON, HTML
// and CSS. Python, R, Julia and Lean keep Folio's own grammars (mathcode.ts).
import Prism from "./prismGlobal.ts";
import "prismjs/components/prism-clike.js";
import "prismjs/components/prism-c.js";
import "prismjs/components/prism-cpp.js";
import "prismjs/components/prism-java.js";
import "prismjs/components/prism-rust.js";
import "prismjs/components/prism-go.js";
import "prismjs/components/prism-javascript.js";
import "prismjs/components/prism-typescript.js";
import "prismjs/components/prism-matlab.js";
import "prismjs/components/prism-haskell.js";
import "prismjs/components/prism-latex.js";
import "prismjs/components/prism-sql.js";
import "prismjs/components/prism-bash.js";
import "prismjs/components/prism-json.js";
import "prismjs/components/prism-markup.js";
import "prismjs/components/prism-css.js";

export const prismLanguages = Prism.languages;
