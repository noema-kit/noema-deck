// Paths as the page shows and matches them: a path's name and folder, where
// it lies from a root, how it reads from `~`, and how well a name matches
// what was typed.

export const slash = (path: string) => path.replace(/\/+$/, "") || "/";
export const nameOf = (path: string) => slash(path).split("/").pop() || path;
export const parentOf = (path: string) => slash(path).replace(/\/[^/]*$/, "") || "/";
export const inside = (path: string, folder: string) => path === folder || path.startsWith(folder === "/" ? "/" : `${slash(folder)}/`);
/** Where `path` lies from `root`, or null when it is `root` itself or outside it. */
export const relative = (path: string, root?: string | null) => (root && inside(path, root) && path !== root ? path.slice(slash(root).length + 1) : null);
/** A path as the person reads it, from `~`. */
export const shortPath = (path: string) => path.replace(/^\/Users\/[^/]+/, "~");

/** How well `name` matches `query`, its letters in order, or -1. Earlier, closer and in the file's own name counts for more. */
export function score(name: string, query: string) {
  const lower = name.toLowerCase();
  const base = lower.lastIndexOf("/") + 1;
  let at = 0;
  let total = 0;
  let last = -2;
  for (const letter of query) {
    const found = lower.indexOf(letter, at);
    if (found < 0) return -1;
    total += (found === last + 1 ? 3 : 1) + (found >= base ? 2 : 0);
    last = found;
    at = found + 1;
  }
  return total - name.length / 100;
}

/** `%XX` in a link turned back into what it stands for, or the text as written when it is not such. */
export const decode = (text: string) => {
  try {
    return decodeURIComponent(text);
  } catch {
    return text;
  }
};
