// The editor in the side panel: CodeMirror on one file, or on a changed file
// with what was committed shown inline above each change. It loads only when
// a file is first opened, so the window starts as quickly as before.
//
// Colours come from the page: the theme's tokens for the editor itself, and
// for the code the terminal palette's colours, which `side.ts` sets as
// `--syntax-*` so the editor reads in every theme and mode.
//
// Settings may give every editor Vim's keys, where `:w` saves.

import { defaultKeymap, history, historyKeymap, indentWithTab } from "@codemirror/commands";
import { bracketMatching, HighlightStyle, indentOnInput, LanguageDescription, syntaxHighlighting } from "@codemirror/language";
import { languages } from "@codemirror/language-data";
import { unifiedMergeView } from "@codemirror/merge";
import { highlightSelectionMatches, search, searchKeymap } from "@codemirror/search";
import { Compartment, EditorState, type Extension, Prec, type Text } from "@codemirror/state";
import { drawSelection, EditorView, highlightActiveLine, highlightActiveLineGutter, highlightSpecialChars, keymap, lineNumbers } from "@codemirror/view";
import { tags } from "@lezer/highlight";
import { vim, Vim } from "@replit/codemirror-vim";
import { kept as choice } from "../shared/dom";

/** What the side panel asks of the editor it opened. */
export interface Editor {
  view: EditorView;
  /** The text as it stands. */
  text(): string;
  /** Puts in `text`, as the file now reads, keeping the reader's place. */
  replace(text: string): void;
  /** Marks the text as it stands as saved. */
  saved(): void;
  goTo(line: number, column?: number): void;
  destroy(): void;
}

export interface Options {
  name: string; // The file's name, which says its language.
  text: string;
  /** The text as last committed, shown above each change, or null for a file that is new. */
  original?: string | null;
  writable: boolean;
  /** Whether each change offers Revert, which puts it back as it was before. As `writable` unless given. */
  revertable?: boolean;
  /** Called after a change was put back. */
  reverted?(): void;
  /** Called with the line a double click lands on. */
  opened?(line: number): void;
  /** Called with the number and the text of a line whose number is clicked. */
  noted?(line: number, text: string): void;
  /** Whether it sits in a list, as tall as its text, rather than filling and scrolling its place. */
  inline?: boolean;
  /** Called when the text comes to differ from what was saved, and when it no longer does. */
  changed?(dirty: boolean): void;
  /** Saves the text, as Vim's `:w` asks. */
  save?(): void;
  /** Draws the text as it reads, with its own language, in place of line numbers. */
  prose?: Extension;
}

const code = (name: string) => `var(--syntax-${name})`;

const style = HighlightStyle.define([
  { tag: [tags.keyword, tags.controlKeyword, tags.operatorKeyword, tags.definitionKeyword, tags.moduleKeyword, tags.modifier, tags.self], color: code("keyword") },
  { tag: [tags.string, tags.special(tags.string), tags.regexp, tags.character, tags.monospace], color: code("string") },
  { tag: [tags.number, tags.bool, tags.null, tags.atom, tags.unit, tags.escape], color: code("constant") },
  { tag: [tags.comment, tags.lineComment, tags.blockComment, tags.docComment, tags.quote], color: code("comment"), fontStyle: "italic" },
  { tag: [tags.function(tags.variableName), tags.function(tags.propertyName), tags.function(tags.definition(tags.variableName)), tags.macroName], color: code("function") },
  { tag: [tags.typeName, tags.className, tags.namespace, tags.attributeName], color: code("type") },
  { tag: [tags.tagName, tags.labelName, tags.meta, tags.processingInstruction], color: code("tag") },
  { tag: [tags.heading, tags.strong], fontWeight: "600" },
  { tag: tags.heading, color: code("function") },
  { tag: tags.emphasis, fontStyle: "italic" },
  { tag: tags.strikethrough, textDecoration: "line-through" },
  { tag: [tags.link, tags.url], color: code("constant"), textDecoration: "underline" },
  { tag: tags.invalid, color: "var(--danger)" },
]);

const look = EditorView.theme({
  "&": { height: "100%", color: "var(--ink)", backgroundColor: "var(--surface)", fontSize: "var(--code-size, 13px)" },
  "&.cm-focused": { outline: "none" },
  ".cm-scroller": { fontFamily: "var(--font-mono)", lineHeight: "var(--code-line, 1.5)", overscrollBehavior: "contain" },
  ".cm-content": { padding: "8px 0 40vh", caretColor: "var(--accent)" },
  ".cm-gutters": { backgroundColor: "var(--surface)", color: "var(--muted)", border: "none", paddingLeft: "6px" },
  ".cm-lineNumbers .cm-gutterElement": { minWidth: "3ch", padding: "0 10px 0 4px", opacity: "0.7" },
  ".cm-activeLine": { backgroundColor: "var(--field)" },
  ".cm-activeLineGutter": { backgroundColor: "transparent", color: "var(--ink)" },
  ".cm-activeLineGutter.cm-gutterElement": { opacity: "1" },
  ".cm-cursor, .cm-dropCursor": { borderLeftColor: "var(--accent)", borderLeftWidth: "2px" },
  "&.cm-focused > .cm-scroller > .cm-selectionLayer .cm-selectionBackground, .cm-selectionBackground, .cm-content ::selection": {
    backgroundColor: "color-mix(in srgb, var(--accent) 24%, transparent)",
  },
  ".cm-selectionMatch": { backgroundColor: "color-mix(in srgb, var(--accent) 12%, transparent)" },
  ".cm-searchMatch": { backgroundColor: "color-mix(in srgb, var(--ready) 30%, transparent)", outline: "none" },
  ".cm-searchMatch.cm-searchMatch-selected": { backgroundColor: "color-mix(in srgb, var(--ready) 60%, transparent)" },
  ".cm-matchingBracket, &.cm-focused .cm-matchingBracket": { backgroundColor: "var(--accent-wash)", outline: "1px solid var(--accent-line)" },
  ".cm-panels": { backgroundColor: "var(--raised)", color: "var(--ink)" },
  ".cm-panels.cm-panels-top": { borderBottom: "1px solid var(--line)" },
  ".cm-panel.cm-search": { padding: "6px 8px", fontFamily: "var(--font-ui)", fontSize: "12px" },
  ".cm-panel.cm-search label": { fontSize: "12px" },
  ".cm-textfield": { background: "var(--field)", border: "1px solid var(--line)", borderRadius: "6px", color: "var(--ink)", padding: "3px 6px" },
  ".cm-button": { backgroundImage: "none", background: "var(--field)", border: "1px solid var(--line)", borderRadius: "6px", color: "var(--ink)" },
  ".cm-panel.cm-search [name=close]": { color: "var(--muted)" },
  // The change against the last commit: added lines washed, removed ones above them.
  ".cm-changedLine, .cm-insertedLine": { backgroundColor: "color-mix(in srgb, var(--live) 14%, transparent)" },
  ".cm-changedText": { background: "color-mix(in srgb, var(--live) 34%, transparent)" },
  ".cm-deletedChunk": { backgroundColor: "color-mix(in srgb, var(--danger) 12%, transparent)", paddingLeft: "6px", paddingRight: "72px" },
  ".cm-deletedChunk .cm-deletedLine": { whiteSpace: "pre-wrap", overflowWrap: "anywhere" },
  ".cm-deletedChunk .cm-deletedText, .cm-deletedLine del": { background: "color-mix(in srgb, var(--danger) 28%, transparent)", textDecoration: "none" },
  ".cm-changeGutter": { width: "3px", paddingLeft: "0" },
  ".cm-changedLineGutter": { background: "var(--live)" },
  ".cm-deletedLineGutter": { background: "var(--danger)" },
  // As specific as the merge view's own light and dark rules, and later.
  "&.cm-editor .cm-collapsedLines": { background: "var(--field)", color: "var(--muted)", fontFamily: "var(--font-ui)", fontSize: "12px", padding: "4px 12px" },
  ".cm-chunkButtons": { position: "absolute", insetInlineEnd: "8px", zIndex: "1" },
  ".cm-deletedChunk .cm-revert": { font: "500 11px var(--font-ui)", color: "var(--muted)", background: "var(--surface)", border: "1px solid var(--line)", borderRadius: "5px", padding: "1px 7px" },
  ".cm-deletedChunk .cm-revert:hover": { color: "var(--ink)", borderColor: "var(--accent-line)" },
  // Vim's block cursor and the line below that shows its mode and takes its commands.
  "&.cm-editor .cm-fat-cursor": { background: "color-mix(in srgb, var(--accent) 45%, transparent)" },
  "&.cm-editor:not(.cm-focused) .cm-fat-cursor": { background: "none", outline: "1px solid var(--accent)" },
  ".cm-panels.cm-panels-bottom": { borderTop: "1px solid var(--line)" },
  ".cm-vim-panel": { fontFamily: "var(--font-mono)", fontSize: "12px", lineHeight: "20px", color: "var(--muted)", padding: "1px 10px" },
  ".cm-vim-panel span": { fontFamily: "inherit" },
  // Plain text on the line, not the page's own fields; and the keys typed so far once, in the command itself.
  ".cm-vim-panel input": { width: "auto", height: "20px", padding: "0", border: "none", borderRadius: "0", background: "transparent", color: "var(--ink)", font: "inherit" },
  ".cm-vim-panel:has(input) > span:last-child": { display: "none" },
});

// Ahead of the editor's own look, whose room below the text is for a file that scrolls.
const INLINE = Prec.highest(EditorView.theme({ "&": { height: "auto" }, ".cm-content": { padding: "4px 0" }, ".cm-scroller": { overflow: "visible" } }));

/** Words and prose wrap, as does a comparison, so a narrow panel shows each change whole; code keeps its lines. */
const PROSE = /\.(md|markdown|mdx|txt|rst|org|adoc|tex)$/i;

// Vim's keys, which Settings turns on and off in every editor at once.
const keys = new Compartment();
let vimKeys = choice("editor-keys") === "vim";
const editors = new Map<EditorView, Options>(); // Each editor open, with what it was opened with.
const keysFor = (options: Options) => (vimKeys ? vim({ status: !options.inline }) : []);

Vim.defineEx("write", "w", (cm) => editors.get(cm.cm6)?.save?.());

/** Gives every editor, open or to come, Vim's keys or the usual ones. */
export function useVim(on: boolean) {
  vimKeys = on;
  for (const [view, options] of editors) view.dispatch({ effects: keys.reconfigure(keysFor(options)) });
}

/** Opens an editor on `options.text` in `parent`. Its language loads after it shows. */
export function makeEditor(parent: HTMLElement, options: Options): Editor {
  const language = new Compartment();
  let kept: Text | null = null; // The text as last saved; none while the editor puts in a file's text itself.
  let dirty = false;
  const mark = (now: boolean) => {
    if (now === dirty) return;
    dirty = now;
    options.changed?.(now);
  };
  // Text drawn as it reads has no line numbers, nor a line marked as the one in use.
  const numbered = options.prose
    ? []
    : [
        lineNumbers({
          domEventHandlers: {
            mousedown: (view, block) => {
              const line = view.state.doc.lineAt(block.from);
              options.noted?.(line.number, line.text);
              return Boolean(options.noted);
            },
          },
        }),
        highlightActiveLineGutter(),
        highlightActiveLine(),
      ];
  const extensions: Extension[] = [
    // Ahead of the other keys, as Vim asks.
    keys.of(keysFor(options)),
    numbered,
    highlightSpecialChars(),
    history(),
    drawSelection(),
    indentOnInput(),
    bracketMatching(),
    highlightSelectionMatches(),
    search({ top: true }),
    syntaxHighlighting(style),
    look,
    language.of(options.prose ?? []),
    // Saving is Deck's own shortcut, which the person may move.
    keymap.of([...searchKeymap, ...historyKeymap, indentWithTab, ...defaultKeymap]),
    EditorState.readOnly.of(!options.writable),
    EditorView.updateListener.of((update) => {
      if (update.docChanged && kept) mark(!update.state.doc.eq(kept));
    }),
  ];
  if (PROSE.test(options.name) || options.prose || options.original !== undefined) extensions.push(EditorView.lineWrapping);
  if (options.text.includes("\r\n")) extensions.push(EditorState.lineSeparator.of("\r\n"));
  if (options.original !== undefined) {
    extensions.push(
      unifiedMergeView({
        original: options.original ?? "",
        gutter: true,
        highlightChanges: true,
        syntaxHighlightDeletions: true,
        collapseUnchanged: { margin: 3, minSize: 6 },
        // Each change can be put back as it was. Taking one into the text
        // before would mean nothing here.
        mergeControls: (options.revertable ?? options.writable) && ((kind, act) => {
          if (kind === "accept") return document.createElement("span");
          const button = Object.assign(document.createElement("button"), { type: "button", className: "cm-revert", textContent: "Revert", title: "Put this change back as it was" });
          button.addEventListener("mousedown", (event) => {
            act(event);
            options.reverted?.();
          });
          return button;
        }),
      }),
    );
  }
  if (options.inline) extensions.push(INLINE);
  if (options.opened) {
    const opened = options.opened;
    extensions.push(EditorView.domEventHandlers({
      dblclick: (event, view) => {
        const at = view.posAtCoords({ x: event.clientX, y: event.clientY });
        if (at !== null) opened(view.state.doc.lineAt(at).number);
      },
    }));
  }
  const view = new EditorView({ parent, state: EditorState.create({ doc: options.text, extensions }) });
  kept = view.state.doc;
  editors.set(view, options);

  const found = options.prose ? null : LanguageDescription.matchFilename(languages, options.name);
  found?.load().then((support) => view.dispatch({ effects: language.reconfigure(support) }), () => {});

  return {
    view,
    text: () => view.state.doc.toString(),
    replace(text) {
      const { scrollTop } = view.scrollDOM;
      const head = Math.min(view.state.selection.main.head, text.length);
      kept = null;
      view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: text }, selection: { anchor: head } });
      kept = view.state.doc;
      mark(false);
      view.scrollDOM.scrollTop = scrollTop;
    },
    saved() {
      kept = view.state.doc;
      mark(false);
    },
    goTo(line, column = 1) {
      const doc = view.state.doc;
      const at = doc.line(Math.max(1, Math.min(line, doc.lines)));
      const pos = Math.min(at.from + Math.max(0, column - 1), at.to);
      view.dispatch({ selection: { anchor: pos }, effects: EditorView.scrollIntoView(pos, { y: "center" }) });
    },
    destroy() {
      editors.delete(view);
      view.destroy();
    },
  };
}
