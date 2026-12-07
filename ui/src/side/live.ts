// Markdown drawn as it reads while it is written, as Obsidian's Live Preview
// and Typora show it: headings, emphasis, links, lists, tasks, quotes, code,
// tables, math and pictures take their look in place, and the marks that
// make each show again where the selection touches it. It is the editor's
// own text, so Vim's keys, undo and saving work as in the source.
//
// The decorations come from a state field rather than a view plugin, so a
// formula or a picture may stand in for whole lines. A move of the cursor
// alone draws again only the blocks it left and entered.

import { markdown, markdownLanguage } from "@codemirror/lang-markdown";
import { syntaxTree } from "@codemirror/language";
import { languages } from "@codemirror/language-data";
import { type EditorState, type Extension, Prec, type Range, type SelectionRange, StateField } from "@codemirror/state";
import { Decoration, type DecorationSet, EditorView, WidgetType } from "@codemirror/view";
import type { SyntaxNode } from "@lezer/common";
import { el } from "../shared/dom";
import { Vault } from "../markdown/extend";
import { embedded, go, type Links, PICTURE, picture } from "../markdown/markdown";

/** Front matter at the head of a note, which reads as YAML, not as Markdown. */
const FRONT = /^---\r?\n[\s\S]*?\r?\n---(?:\r?\n|$)/;
/** Marks hidden with the space after them, as `# ` and `> `. */
const SPACED = new Set(["HeaderMark", "QuoteMark"]);
/** Inline elements whose marks hide until the selection touches them, and the look each takes. */
const INLINE: Record<string, string> = {
  Emphasis: "cm-md-em",
  StrongEmphasis: "cm-md-strong",
  Strikethrough: "cm-md-strike",
  Highlight: "cm-md-highlight",
  InlineCode: "cm-md-code",
};

const hidden = Decoration.replace({});
const look = (className: string, attributes?: Record<string, string>) => Decoration.mark({ class: className, attributes });
const lineLook = (className: string) => Decoration.line({ class: className });

class Bullet extends WidgetType {
  eq() {
    return true;
  }
  toDOM() {
    return el("span", { className: "cm-md-bullet", textContent: "•" });
  }
}

/** A task's box, which ticks or clears the task in the text. */
class Check extends WidgetType {
  constructor(readonly done: boolean) {
    super();
  }
  eq(other: Check) {
    return other.done === this.done;
  }
  toDOM(view: EditorView) {
    const box = el("input", { type: "checkbox", className: "cm-md-check", checked: this.done });
    box.addEventListener("mousedown", (event) => {
      event.preventDefault();
      const at = view.posAtDOM(box) + 1;
      view.dispatch({ changes: { from: at, to: at + 1, insert: this.done ? " " : "x" } });
    });
    return box;
  }
}

/** A formula, drawn by KaTeX once it loads, in its source's words until then. */
class Formula extends WidgetType {
  constructor(readonly tex: string, readonly display: boolean) {
    super();
  }
  eq(other: Formula) {
    return other.tex === this.tex && other.display === this.display;
  }
  // A formula set apart is about this tall, so the page jumps little as it draws.
  get estimatedHeight() {
    return this.display ? 56 : -1;
  }
  toDOM() {
    const box = el(this.display ? "div" : "span", { className: `cm-md-math${this.display ? " display" : ""}`, textContent: this.tex });
    import("../markdown/math").then(({ math }) => math(box, this.tex, this.display));
    return box;
  }
}

/** A picture, by a path from the note's folder or, embedded as Obsidian does, by its name. */
class Picture extends WidgetType {
  constructor(readonly source: string, readonly alt: string, readonly embed: boolean, readonly folder: string, readonly links: Links) {
    super();
  }
  eq(other: Picture) {
    return other.source === this.source && other.alt === this.alt;
  }
  toDOM() {
    const shown = this.embed ? embedded(this.source, this.alt, this.links) : picture(this.source, this.alt, this.folder, this.links);
    return el("span", { className: "cm-md-picture" }, shown);
  }
}

/**
 * The decorations for `state` from `from` to `to`, the ends of blocks: each
 * element drawn, its marks shown only where the selection touches it.
 */
function draw(state: EditorState, folder: string, links: Links, from = 0, to = state.doc.length) {
  const { doc, selection } = state;
  const found: Range<Decoration>[] = [];
  const touches = (from: number, to: number) => selection.ranges.some((range) => range.from <= to && range.to >= from);
  const lineTouched = (at: number) => {
    const line = doc.lineAt(at);
    return touches(line.from, line.to);
  };
  const eachLine = (from: number, to: number, className: string) => {
    for (let at = doc.lineAt(from).number; at <= doc.lineAt(to).number; at++) found.push(lineLook(className).range(doc.line(at).from));
  };
  const hide = (from: number, to: number) => from < to && found.push(hidden.range(from, to));
  const text = (node: { from: number; to: number }) => doc.sliceString(node.from, node.to);
  const owner = (node: SyntaxNode) => node.parent ?? node;

  const start = frontOf(state);
  if (start && from === 0) eachLine(0, start - 1, "cm-md-front");

  syntaxTree(state).iterate({
    from: Math.max(from, start),
    to,
    enter(ref) {
      const { name, from, to } = ref;
      if (from < start) return;
      const node = ref.node;
      const heading = /^(?:ATX|Setext)Heading(\d)$/.exec(name);
      if (heading) return eachLine(from, to, `cm-md-heading cm-md-h${heading[1]}`);
      if (name in INLINE) return void found.push(look(INLINE[name]).range(from, to));
      switch (name) {
        case "HeaderMark":
        case "QuoteMark": {
          if (owner(node).name.startsWith("Setext")) return void found.push(look("cm-md-faint").range(from, to));
          if (lineTouched(from)) return;
          const space = SPACED.has(name) && doc.sliceString(to, to + 1) === " " ? 1 : 0;
          // A closing `##` drops the space before it instead.
          const before = to === doc.lineAt(from).to && doc.sliceString(from - 1, from) === " " ? 1 : 0;
          return void hide(from - before, to + (before ? 0 : space));
        }
        case "EmphasisMark":
        case "StrikethroughMark":
        case "HighlightMark":
        case "CodeMark":
        case "TableDelimiter": {
          // A code block's fences hide while the cursor is outside the block, as inline marks do outside theirs.
          const shown = name === "TableDelimiter" || touches(owner(node).from, owner(node).to);
          return void (shown ? found.push(look("cm-md-faint").range(from, to)) : hide(from, to));
        }
        case "CodeInfo":
          return void found.push(look("cm-md-faint").range(from, to));
        case "Escape":
          return void (touches(from, to) || hide(from, from + 1));
        case "Blockquote":
          eachLine(from, to, "cm-md-quote");
          return;
        case "FencedCode":
        case "CodeBlock":
          eachLine(from, to, "cm-md-codeblock");
          if (name === "FencedCode") {
            found.push(lineLook("cm-md-fence-open").range(doc.lineAt(from).from));
            found.push(lineLook("cm-md-fence-close").range(doc.lineAt(to).from));
          }
          return;
        case "Table":
          eachLine(from, to, "cm-md-table");
          return;
        case "HorizontalRule":
          if (lineTouched(from)) return;
          found.push(lineLook("cm-md-hr").range(doc.lineAt(from).from));
          return void hide(from, to);
        case "ListMark": {
          if (lineTouched(from)) return;
          const item = owner(node);
          if (item.getChild("Task")) return void hide(from, doc.sliceString(to, to + 1) === " " ? to + 1 : to);
          if (item.parent?.name === "BulletList") found.push(Decoration.replace({ widget: new Bullet() }).range(from, to));
          return;
        }
        case "TaskMarker":
          if (lineTouched(from)) return;
          return void found.push(Decoration.replace({ widget: new Check(/x/i.test(text(ref))) }).range(from, to));
        case "Link": {
          const marks = node.getChildren("LinkMark");
          const url = node.getChild("URL");
          const href = url ? text(url) : "";
          if (marks.length < 2) return;
          found.push(look("cm-md-link", href ? { "data-href": href } : undefined).range(marks[0].to, marks[1].from));
          if (!touches(from, to)) {
            hide(from, marks[0].to);
            hide(marks[1].from, to);
          }
          return;
        }
        case "URL":
          if (owner(node).name !== "Link" && owner(node).name !== "Image") found.push(look("cm-md-link", { "data-href": text(ref) }).range(from, to));
          return;
        case "Autolink": {
          const url = node.getChild("URL");
          if (url && !touches(from, to)) {
            hide(from, url.from);
            hide(url.to, to);
          }
          return;
        }
        case "Image": {
          const url = node.getChild("URL");
          const marks = node.getChildren("LinkMark");
          if (!url) return false;
          const alt = marks.length > 1 ? doc.sliceString(marks[0].to, marks[1].from) : "";
          const widget = new Picture(text(url), alt, false, folder, links);
          found.push(touches(from, to) ? Decoration.widget({ widget, side: 1 }).range(to) : Decoration.replace({ widget }).range(from, to));
          return false;
        }
        case "WikiLink":
        case "WikiEmbed": {
          const embed = name === "WikiEmbed";
          const open = from + (embed ? 3 : 2);
          const [target, words = ""] = doc.sliceString(open, to - 2).split("|");
          if (embed && PICTURE.test(target)) {
            const widget = new Picture(target, words, true, folder, links);
            found.push(touches(from, to) ? Decoration.widget({ widget, side: 1 }).range(to) : Decoration.replace({ widget }).range(from, to));
            return false;
          }
          const shown = words ? to - 2 - words.length : open;
          found.push(look("cm-md-link cm-md-wiki", { "data-wiki": target }).range(shown, to - 2));
          if (!touches(from, to)) {
            hide(from, shown);
            hide(to - 2, to);
          }
          return false;
        }
        case "InlineMath":
        case "DisplayMath": {
          if (touches(from, to)) return false;
          const display = name === "DisplayMath";
          // Between `$` or `$$`, or `\(` and `\)` or `\[` and `\]`.
          const raw = text(ref);
          const cut = raw.startsWith("\\") || display ? 2 : 1;
          const tex = raw.slice(cut, -cut).trim();
          // A formula set apart on lines of its own takes their place whole.
          const whole = display && from === doc.lineAt(from).from && to === doc.lineAt(to).to;
          found.push(Decoration.replace({ widget: new Formula(tex, display), block: whole }).range(from, to));
          return false;
        }
        case "Tag":
          return void found.push(look("cm-md-tag").range(from, to));
        case "Remark":
        case "Comment":
        case "FootnoteRef":
          return void found.push(look("cm-md-faint").range(from, to));
      }
    },
  });
  return found;
}

/** Where the front matter at the head of the note ends, or 0. */
const frontOf = (state: EditorState) => FRONT.exec(state.doc.sliceString(0, 8000))?.[0].length ?? 0;

/** The lines of `ranges`, out to the ends of the blocks they lie in, so each block is drawn whole. */
function blocksOf(state: EditorState, ranges: readonly SelectionRange[]) {
  let from = Math.min(...ranges.map((range) => state.doc.lineAt(range.from).from));
  let to = Math.max(...ranges.map((range) => state.doc.lineAt(range.to).to));
  const block = syntaxTree(state).topNode.cursor();
  if (block.firstChild()) {
    do {
      if (block.from > to) break;
      if (block.to < from) continue;
      from = Math.min(from, block.from);
      to = Math.max(to, block.to);
    } while (block.nextSibling());
  }
  return { from: Math.max(from, frontOf(state)), to };
}

const theme = Prec.highest(
  EditorView.theme({
    ".cm-scroller": { fontFamily: "var(--font-ui)", lineHeight: "1.65" },
    ".cm-content": { maxWidth: "760px", margin: "0 auto", padding: "24px 28px 40vh", fontSize: "15px" },
    ".cm-line": { padding: "0" },
    ".cm-md-heading": { fontFamily: "var(--font-display)", fontWeight: "600", lineHeight: "1.3" },
    ".cm-md-heading span": { color: "inherit" },
    ".cm-md-h1": { fontSize: "1.85em", fontWeight: "500", paddingTop: "0.5em" },
    ".cm-md-h2": { fontSize: "1.4em", paddingTop: "0.4em" },
    ".cm-md-h3": { fontSize: "1.15em", paddingTop: "0.3em" },
    ".cm-md-strike": { textDecoration: "line-through", color: "var(--muted)" },
    ".cm-md-highlight": { background: "color-mix(in srgb, var(--ready) 32%, transparent)", borderRadius: "3px" },
    ".cm-md-code": { padding: "0.12em 0.3em", borderRadius: "5px", background: "var(--code-tint)", fontFamily: "var(--font-mono)", fontSize: "0.88em" },
    ".cm-md-link, .cm-md-link span": { color: "var(--accent)", textDecoration: "underline", textDecorationColor: "var(--accent-line)", textUnderlineOffset: "3px" },
    ".cm-md-wiki, .cm-md-wiki span": { textDecorationStyle: "dotted" },
    ".cm-md-faint, .cm-md-faint span": { color: "var(--muted)" },
    ".cm-md-tag": { padding: "1px 7px", borderRadius: "10px", background: "var(--accent-wash)", color: "var(--accent)", fontSize: "0.86em" },
    ".cm-md-bullet": { display: "inline-block", width: "1ch", color: "var(--muted)" },
    ".cm-md-check": { width: "auto", height: "auto", margin: "0 0.4em 0 0", verticalAlign: "-1px", cursor: "pointer" },
    ".cm-md-quote": { borderLeft: "3px solid var(--line)", paddingLeft: "1em !important", color: "var(--muted)" },
    ".cm-md-hr": { background: "linear-gradient(var(--line), var(--line)) center / 100% 1px no-repeat" },
    ".cm-md-codeblock, .cm-md-table, .cm-md-front": { fontFamily: "var(--font-mono)", fontSize: "0.86em", lineHeight: "1.55" },
    ".cm-md-codeblock": { background: "var(--field)", padding: "0 14px !important", borderInline: "1px solid var(--line)" },
    ".cm-md-fence-open": { borderTop: "1px solid var(--line)", borderRadius: "8px 8px 0 0", paddingTop: "6px !important" },
    ".cm-md-fence-close": { borderBottom: "1px solid var(--line)", borderRadius: "0 0 8px 8px", paddingBottom: "6px !important" },
    // Front matter reads as YAML, and a table's cells as plain words between faint pipes.
    ".cm-md-front, .cm-md-front span": { color: "var(--muted)", textDecoration: "none" },
    ".cm-md-table span": { color: "var(--ink)" },
    ".cm-md-table .cm-md-faint": { color: "var(--muted)" },
    ".cm-md-math.display": { display: "block", textAlign: "center", overflowX: "auto" },
    ".cm-md-picture img": { display: "block", maxWidth: "100%", borderRadius: "6px", margin: "4px 0" },
  }),
);

/**
 * Draws Markdown as it reads in the editor, for a note in `folder`. Links
 * open with ⌘ or Control held, as a click alone puts the cursor in them.
 */
export function live(folder: string, links: Links): Extension {
  // A picture is read through the core once while the note is open.
  const pictures = new Map<string, Promise<string | null>>();
  const cached: Links = { ...links, picture: (path) => pictures.get(path) ?? (pictures.set(path, links.picture(path)), pictures.get(path)!) };
  const field = StateField.define<DecorationSet>({
    create: (state) => Decoration.set(draw(state, folder, cached), true),
    update(drawn, tr) {
      if (tr.docChanged || syntaxTree(tr.startState) !== syntaxTree(tr.state)) return Decoration.set(draw(tr.state, folder, cached), true);
      if (!tr.selection) return drawn;
      // Only the blocks the selection left or entered change their look.
      const { from, to } = blocksOf(tr.state, [...tr.startState.selection.ranges, ...tr.state.selection.ranges]);
      if (from > to) return drawn;
      return drawn.update({ filterFrom: from, filterTo: to, filter: (start) => start < from || start > to, add: draw(tr.state, folder, cached, from, to), sort: true });
    },
    provide: (field) => EditorView.decorations.from(field),
  });
  const follow = EditorView.domEventHandlers({
    mousedown(event) {
      if (!(event.metaKey || event.ctrlKey)) return false;
      const link = (event.target as Element).closest?.<HTMLElement>("[data-href], [data-wiki]");
      if (!link) return false;
      event.preventDefault();
      const { href, wiki } = link.dataset;
      if (href) go(href, folder, links);
      else if (wiki) links.resolve(wiki.split("#")[0]).then((path) => path && links.open(path, null));
      return true;
    },
  });
  return [markdown({ base: markdownLanguage, codeLanguages: languages, extensions: [Vault] }), field, follow, theme];
}
