// What Markdown in a personal vault holds beyond GitHub's: Obsidian's links
// to notes and embeds, callouts' first lines, highlights, comments and tags,
// TeX math and footnotes, as Obsidian and Pandoc write them, and the
// directives Codex's desktop app has it write in replies. Each is a node the
// parser adds; `markdown.ts` draws them.

import { type BlockContext, type DelimiterType, InlineContext, type Line, type MarkdownConfig } from "@lezer/markdown";

const HighlightDelimiter: DelimiterType = { resolve: "Highlight", mark: "HighlightMark" };
const SPACE = /\s|^$/;
const PUNCTUATION = /[\p{P}\p{S}]/u;
const FOOTNOTE = /^\[\^[^\]\s]+\]:/;
/** A directive's attributes, as `name="value"` or `name=value`. */
const ATTRIBUTES = String.raw`(?:[^"}\n]|"(?:[^"\\\n]|\\.)*")*`;
/** Codex's own directive in a line, as `:codex-file-citation{path="…"}`. */
const CITATION = new RegExp(String.raw`^:codex-[\w-]+\{${ATTRIBUTES}\}`);
/** A line that is only a directive, as `::browser-complete{title="…"}`. */
export const DIRECTIVE = new RegExp(String.raw`^::([a-z][\w-]*)\{(${ATTRIBUTES})\}\s*$`);
/** Chinese, Japanese and Korean letters and their full-width punctuation. */
const CJK = /[\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}\p{Script=Hangul}\u3000-\u303f\uff00-\uffef]/u;

/** Whether what follows a `$` that may close math lets it close. */
const closes = (cx: InlineContext, at: number) => {
  const before = cx.char(at - 1);
  const after = cx.char(at + 1);
  return before !== 32 && before !== 9 && !(after >= 48 && after <= 57);
};

export const Vault: MarkdownConfig = {
  defineNodes: ["Highlight", "HighlightMark", "WikiLink", "WikiEmbed", "Remark", "Tag", "InlineMath", "DisplayMath", "FootnoteRef", "FootnoteDefinition", "Citation", "Directive"],
  parseInline: [
    {
      // `**卷（Volume）**是`: CommonMark closes a run of `*` or `_` after
      // punctuation only before a space or more punctuation, so this stays
      // plain, as on GitHub. Beside a Chinese, Japanese or Korean character
      // punctuation no longer blocks it, as markdown-cjk-friendly reads it.
      name: "CjkEmphasis",
      parse(cx, next, start) {
        if (next !== 42 && next !== 95) return -1;
        let end = start + 1;
        while (cx.char(end) === next) end++;
        const before = cx.slice(start - 1, start);
        const after = cx.slice(end, end + 1);
        const [cjkBefore, cjkAfter] = [CJK.test(before), CJK.test(after)];
        if (!cjkBefore && !cjkAfter) return -1;
        const [pBefore, pAfter] = [PUNCTUATION.test(before), PUNCTUATION.test(after)];
        const [sBefore, sAfter] = [SPACE.test(before), SPACE.test(after)];
        const left = !sAfter && (!pAfter || sBefore || pBefore || cjkBefore);
        const right = !sBefore && (!pBefore || sAfter || pAfter || cjkAfter);
        const open = left && (next === 42 || !right || pBefore);
        const close = right && (next === 42 || !left || pAfter);
        const type = next === 42 ? InlineContext.emphasisAsterisk : InlineContext.emphasisUnderscore;
        return cx.addDelimiter(type, start, end, open, close);
      },
      before: "Emphasis",
    },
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
      // \(x^2\) in a line, and \[…\] set apart, as LaTeX writes them and
      // agents often answer; before escapes, which would take the backslash.
      name: "BracketMath",
      parse(cx, next, pos) {
        const open = cx.char(pos + 1);
        if (next !== 92 || (open !== 40 && open !== 91)) return -1;
        const end = open === 40 ? "\\)" : "\\]";
        const close = cx.slice(pos + 2, cx.end).indexOf(end);
        if (close < 0) return -1;
        return cx.addElement(cx.elt(open === 40 ? "InlineMath" : "DisplayMath", pos, pos + 4 + close));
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
    {
      // :codex-file-citation{path="…" purpose="source"}, which Codex writes
      // where a file's name would go.
      name: "Citation",
      parse(cx, next, pos) {
        if (next !== 58 || cx.char(pos + 1) !== 99) return -1;
        const found = CITATION.exec(cx.slice(pos, Math.min(cx.end, pos + 2000)));
        return found ? cx.addElement(cx.elt("Citation", pos, pos + found[0].length)) : -1;
      },
    },
  ],
  parseBlock: [
    {
      // ::browser-complete{title="…"} and the like, a line to itself.
      name: "Directive",
      parse(cx: BlockContext, line: Line) {
        if (!DIRECTIVE.test(line.text.slice(line.pos))) return false;
        cx.addElement(cx.elt("Directive", cx.lineStart + line.pos, cx.lineStart + line.text.length));
        cx.nextLine();
        return true;
      },
      endLeaf: (_cx, line) => DIRECTIVE.test(line.text.slice(line.pos)),
      before: "LinkReference",
    },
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
