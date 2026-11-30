// What Markdown in a personal vault holds beyond GitHub's: Obsidian's links
// to notes and embeds, callouts' first lines, highlights, comments and tags,
// and TeX math and footnotes, as Obsidian and Pandoc write them. Each is a
// node the parser adds; `markdown.ts` draws them.

import type { BlockContext, DelimiterType, InlineContext, Line, MarkdownConfig } from "@lezer/markdown";

const HighlightDelimiter: DelimiterType = { resolve: "Highlight", mark: "HighlightMark" };
const SPACE = /\s|^$/;
const PUNCTUATION = /[\p{P}\p{S}]/u;
const FOOTNOTE = /^\[\^[^\]\s]+\]:/;

/** Whether what follows a `$` that may close math lets it close. */
const closes = (cx: InlineContext, at: number) => {
  const before = cx.char(at - 1);
  const after = cx.char(at + 1);
  return before !== 32 && before !== 9 && !(after >= 48 && after <= 57);
};

export const Vault: MarkdownConfig = {
  defineNodes: ["Highlight", "HighlightMark", "WikiLink", "WikiEmbed", "Remark", "Tag", "InlineMath", "DisplayMath", "FootnoteRef", "FootnoteDefinition"],
  parseInline: [
    {
      // ==marked==, as Obsidian highlights.
      name: "Highlight",
      parse(cx, next, pos) {
        if (next !== 61 || cx.char(pos + 1) !== 61 || cx.char(pos + 2) === 61) return -1;
        const before = cx.slice(pos - 1, pos);
        const after = cx.slice(pos + 2, pos + 3);
        const [spaceBefore, spaceAfter] = [SPACE.test(before), SPACE.test(after)];
        const [markBefore, markAfter] = [PUNCTUATION.test(before), PUNCTUATION.test(after)];
        return cx.addDelimiter(HighlightDelimiter, pos, pos + 2, !spaceAfter && (!markAfter || spaceBefore || markBefore), !spaceBefore && (!markBefore || spaceAfter || markAfter));
      },
      after: "Emphasis",
    },
    {
      // [[note]], [[note#heading|words]], and ![[picture.png|300]] to embed.
      name: "WikiLink",
      parse(cx, next, pos) {
        const embed = next === 33 && cx.char(pos + 1) === 91 && cx.char(pos + 2) === 91;
        if (!embed && !(next === 91 && cx.char(pos + 1) === 91)) return -1;
        const start = pos + (embed ? 3 : 2);
        const rest = cx.slice(start, Math.min(cx.end, start + 400));
        const close = rest.indexOf("]]");
        if (close <= 0 || /[\n[\]]/.test(rest.slice(0, close))) return -1;
        return cx.addElement(cx.elt(embed ? "WikiEmbed" : "WikiLink", pos, start + close + 2));
      },
      before: "Link",
    },
    {
      // %% a comment %%, which Obsidian never shows.
      name: "Remark",
      parse(cx, next, pos) {
        if (next !== 37 || cx.char(pos + 1) !== 37) return -1;
        const close = cx.slice(pos + 2, cx.end).indexOf("%%");
        return close < 0 ? -1 : cx.addElement(cx.elt("Remark", pos, pos + 4 + close));
      },
    },
    {
      // $x^2$ in a line, and $$…$$ set apart, as Pandoc reads dollars: an
      // opening one before no space, a closing one after no space and before
      // no digit, so prices stay prices.
      name: "Math",
      parse(cx, next, pos) {
        if (next !== 36) return -1;
        if (cx.char(pos + 1) === 36) {
          const close = cx.slice(pos + 2, cx.end).indexOf("$$");
          return close < 0 ? -1 : cx.addElement(cx.elt("DisplayMath", pos, pos + 4 + close));
        }
        const first = cx.char(pos + 1);
        if (first === 32 || first === 9 || first === 10 || first === -1) return -1;
        for (let at = pos + 1; at < cx.end; at++) {
          const char = cx.char(at);
          if (char === 92) at++;
          else if (char === 10 && cx.char(at + 1) === 10) return -1;
          else if (char === 36 && at > pos + 1 && closes(cx, at)) return cx.addElement(cx.elt("InlineMath", pos, at + 1));
        }
        return -1;
      },
      before: "Escape",
    },
    {
      // #tag and #area/subject, after a space and not all digits.
      name: "Tag",
      parse(cx, next, pos) {
        if (next !== 35 || (pos > cx.offset && !/\s/.test(cx.slice(pos - 1, pos)))) return -1;
        const found = /^#([\p{L}\p{N}_/-]+)/u.exec(cx.slice(pos, Math.min(cx.end, pos + 120)));
        if (!found || /^[\d/-]+$/.test(found[1])) return -1;
        return cx.addElement(cx.elt("Tag", pos, pos + found[0].length));
      },
    },
    {
      // [^1], a footnote's mark.
      name: "FootnoteRef",
      parse(cx, next, pos) {
        if (next !== 91 || cx.char(pos + 1) !== 94) return -1;
        const found = /^\[\^[^\]\s]+\]/.exec(cx.slice(pos, Math.min(cx.end, pos + 120)));
        return found ? cx.addElement(cx.elt("FootnoteRef", pos, pos + found[0].length)) : -1;
      },
      before: "Link",
    },
  ],
  parseBlock: [
    {
      // [^1]: the footnote, with indented lines after it.
      name: "FootnoteDefinition",
      parse(cx: BlockContext, line: Line) {
        if (!FOOTNOTE.test(line.text.slice(line.pos))) return false;
        const from = cx.lineStart + line.pos;
        let to = cx.lineStart + line.text.length;
        while (cx.nextLine() && /^(?: {2,}|\t)\S/.test(line.text)) to = cx.lineStart + line.text.length;
        cx.addElement(cx.elt("FootnoteDefinition", from, to));
        return true;
      },
      endLeaf: (_cx, line) => FOOTNOTE.test(line.text.slice(line.pos)),
      before: "LinkReference",
    },
  ],
};
