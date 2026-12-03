// TeX math in a Markdown preview, drawn by KaTeX, which loads with the first
// formula. It runs no commands a file could abuse: `trust` stays off, so
// `\href` and the like are refused.

import katex from "katex";
import "katex/dist/katex.min.css";

export function math(into: HTMLElement, tex: string, display: boolean) {
  katex.render(tex, into, { displayMode: display, throwOnError: false, trust: false, strict: "ignore", output: "htmlAndMathml" });
}
