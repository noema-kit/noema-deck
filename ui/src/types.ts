// What the core answers, as the page reads it. Each type mirrors the Rust
// type of the same name in `crates/noema-deck-core`, as JSON spells it;
// `Domain` and `Session` are the core's `DomainView` and `SessionView`.

export type Agent = "claude" | "codex" | "antigravity";
export type DomainId = number;
export type PaneId = number;

/** Names a session: the agent it runs in, and the ID that agent gave it. */
export interface SessionKey {
  agent: Agent;
  id: string;
}

export interface Domain {
  id: DomainId;
  name: string;
  x: number;
  y: number;
  /** Its own sessions and those of its subdomains, each once. */
  sessions: SessionKey[];
  /** When one of them last changed, in Unix seconds. */
  updated: number | null;
}

export interface Session extends SessionKey {
  title: string;
  folder: string | null;
  updated: number;
  /** The host it runs on, over SSH, where its folder then is. Left out on this machine. */
  host?: string;
  domains: DomainId[];
}

/** A session assigned to domains that its agent no longer lists. */
export interface MissingSession extends SessionKey {
  domains: DomainId[];
}

/** A pane kept for the next run: a session, or a shell in a folder, with its keeper, which may still run it. */
export type OpenPane = ({ kind: "session"; session: SessionKey } | { kind: "shell"; folder: string; name: string | null; host?: string | null }) & { keeper?: string | null };
export type Direction = "row" | "column";
/**
 * How kept panes tile: a group of tabs, each a pane by its place in `open`,
 * with the one in front; a pane alone, as Deck kept it before it had tabs;
 * or a split of parts.
 */
export type Layout = number | { tabs: number[]; front: number } | { dir: Direction; items: Layout[]; sizes: number[] };

export interface OpenPanes {
  open: OpenPane[];
  layout: Layout | null;
}

export type Mode = "system" | "light" | "dark";

export interface Appearance {
  theme: string;
  mode: Mode;
  interface_font: string | null;
  terminal_font: string | null;
  terminal_size: number;
  line_height: number;
}

/** The keys the person moved, by action. */
export type Shortcuts = Record<string, string>;

export interface Profile {
  name: string | null;
  avatar: string | null;
}

/** The answer to every "map" request. */
export interface Snapshot {
  domains: Domain[];
  links: [parent: DomainId, child: DomainId][];
  sessions: Session[];
  missing: MissingSession[];
  last_folder: string | null;
  last_agent: Agent;
  /** New sessions whose agent has since chosen their ID: the ID given, then the one chosen. */
  replaced: [SessionKey, SessionKey][];
  /** New sessions their agent has not stored yet. */
  waiting: SessionKey[];
  panes: OpenPanes;
  appearance: Appearance;
  shortcuts: Shortcuts;
  profile: Profile;
  hosts: Host[];
}

/** A machine reached over SSH: one the person's `ssh` config names, or one added in Deck. */
export interface Host {
  name: string;
  /** What `ssh` is given: the config's alias, or `user@machine`. */
  address: string;
  port?: number | null;
  /** The folder shells and new sessions start in there. */
  folder?: string | null;
  /** Whether the `ssh` config names it, so Deck keeps only its folder. */
  config: boolean;
  /** Its user, machine and port as far as known. */
  detail: string;
  /** Whether Deck keeps a password for it, in the Keychain. The password itself never comes here. */
  password?: boolean;
  /** Whether the person took it out of the lists. */
  hidden?: boolean;
}

/** Whether a host answered, and how. */
export interface Probe {
  reached: boolean;
  millis: number;
  system: string | null;
  error: string | null;
}

/** The answer to a "hosts" request, holding what its command gives. */
export interface HostsReply {
  connected?: string[];
  probe?: Probe;
}

/** The answer to a "pane" request, holding what its command gives. */
export interface PaneReply {
  pane?: PaneId;
  keeper?: string; // The name the pane's keeper is found again by.
  session?: SessionKey;
  data?: string;
  exited?: boolean;
  paths?: (string | null)[];
  folder?: string;
  note?: string; // Something to tell the person about the pane that opened.
}

/** Where a searched phrase was said in a session. */
export interface Hit extends SessionKey {
  count: number;
  before: string;
  found: string;
  after: string;
}

export interface Tokens {
  input: number;
  cached: number;
  written: number;
  output: number;
  replies: number;
}

export interface DayUse extends Tokens {
  day: string;
  agent: Agent;
  model: string;
}

export interface SessionUse extends SessionKey, Tokens {
  day: string;
}

export interface Report {
  days: DayUse[];
  sessions: SessionUse[];
}

export interface Limit {
  name: string;
  used: number;
  resets: number | null;
}

export interface Plan {
  agent: Agent;
  limits: Limit[];
  checked: number | null;
}

export interface Font {
  family: string;
  mono: boolean;
  icons: boolean;
}

export interface Process {
  pid: number;
  parent: number;
  name: string;
  user: string;
  cpu: number;
  memory: number;
  partial: boolean;
  pane: PaneId | null;
}

export interface PaneLoad {
  pane: PaneId;
  cpu: number;
  memory: number;
  processes: number;
}

/** One reading of the machine. */
export interface Sample {
  host: { name: string; system: string; cpu: string; uptime: number };
  cpu: { usage: number; cores: number[]; load: [number, number, number] };
  memory: { total: number; used: number; swap_total: number; swap_used: number };
  gpus: { name: string; usage: number }[];
  disk: { read: number; written: number; volumes: { name: string; mount: string; total: number; available: number }[] };
  network: { received: number; sent: number; total_received: number; total_sent: number };
  processes: Process[];
  panes: PaneLoad[];
}

/** When a file last changed, to the millisecond, and its length. */
export interface Stamp {
  modified: number;
  size: number;
}

/** A folder's entries, folders first. */
export interface Listing {
  folder: string;
  entries: { name: string; dir: boolean; ignored: boolean }[];
  more: number; // Entries left out of a long folder.
  missing: boolean;
}

/** A file as the editor opens it: its text, or its picture, or neither when it is too large or not text. */
export interface OpenedFile {
  path: string;
  text?: string;
  picture?: string;
  stamp: Stamp | null;
  binary: boolean;
  large: boolean;
  writable: boolean;
}

export type ChangeKind = "modified" | "added" | "deleted" | "renamed" | "untracked" | "conflicted";

/** What changes are compared against: the last commit, the index, or where the branch left the default one. */
export type Base = "uncommitted" | "staged" | "unstaged" | "branch";

/** A repository, or a worktree of one, to compare in. */
export interface Repo {
  root: string;
  name: string; // Its remote's name, else its folder's.
  branch: string | null;
  worktree: boolean;
}

/** A place a search found its text, from the folder searched. */
export interface Match {
  path: string;
  line: number;
  text: string;
}

/** A file changed since the last commit, from the repository's top folder. */
export interface Change {
  path: string;
  from?: string;
  kind: ChangeKind;
  added: number | null;
  removed: number | null;
  stamp: Stamp | null; // When the file in the work tree last changed.
}

/** The uncommitted changes of a repository, and the files a session wrote in it. */
export interface Changes {
  root: string | null;
  name: string | null; // What the repository is called: its remote's name, else its folder's.
  branch: string | null;
  base: Base;
  against?: string; // For a branch's changes, the branch compared against.
  files: Change[];
  more: number;
  written?: string[];
}

export interface FilesReply {
  folders?: Listing[];
  file?: OpenedFile;
  stamps?: (Stamp | null)[];
  conflict?: boolean;
  changes?: Changes;
  diff?: { before: string | null; binary: boolean; file: OpenedFile | null };
  repos?: Repo[];
  names?: string[];
  matches?: Match[];
  more?: number;
}

/** A file or folder another program asked the window to show. */
export interface Target {
  path: string;
  line: number | null;
  column: number | null;
}
