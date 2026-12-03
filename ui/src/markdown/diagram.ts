// Mermaid diagrams in a Markdown preview, which load with the first one. In
// strict mode Mermaid cleans every label and runs nothing a diagram holds, so
// what it draws is placed as it made it, and a link in it leads nowhere. A
// diagram that cannot be drawn fails here, leaving nothing in the page. It
// takes the theme's colours, unless its own `%%{init}%%` sets others.

import mermaid from "mermaid";

let drawn = 0;
let look = "";

/** The page's colour for a token, as Mermaid takes colours. */
const token = (name: string) => getComputedStyle(document.documentElement).getPropertyValue(name).trim();

/** Draws the diagram `code` into `into`, in the light or dark of the page. */
export async function diagram(into: HTMLElement, code: string, dark: boolean, font: string) {
  const colours = {
    darkMode: dark,
    background: token("--surface"),
    primaryColor: token("--raised"),
    primaryTextColor: token("--ink"),
    primaryBorderColor: token("--accent"),
    secondaryColor: token("--field") || token("--raised"),
    tertiaryColor: token("--surface"),
    lineColor: token("--muted"),
    textColor: token("--ink"),
    mainBkg: token("--raised"),
    nodeBorder: token("--accent"),
    clusterBkg: token("--field"),
    edgeLabelBackground: token("--surface"),
    fontFamily: font,
    fontSize: "14px",
  };
  const wanted = JSON.stringify(colours);
  if (look !== wanted) {
    mermaid.initialize({ startOnLoad: false, securityLevel: "strict", suppressErrorRendering: true, theme: "base", themeVariables: colours, fontFamily: font });
    look = wanted;
  }
  const { svg } = await mermaid.render(`deck-diagram-${(drawn += 1)}`, code);
  into.innerHTML = svg;
  into.addEventListener("click", (event) => (event.target as Element).closest("a") && event.preventDefault());
}
