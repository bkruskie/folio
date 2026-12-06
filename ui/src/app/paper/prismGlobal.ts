// Prism's language files (MIT) extend the global `Prism`; this makes the imported core that
// global before prismLanguages.ts loads them (modules run in import order).
import Prism from "prismjs";

(globalThis as unknown as { Prism: typeof Prism }).Prism = Prism;
export default Prism;
