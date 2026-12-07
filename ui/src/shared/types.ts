// What the core answers, as the page reads it. Each type mirrors the Rust
// type of the same name in `crates/noema-deck-core`, as JSON spells it;
// `Domain` and `Session` are the core's `DomainView` and `SessionView`.

export type Agent = "claude" | "codex" | "antigravity" | "acp";

/** An agent named in Settings, run by a command that speaks ACP. */
export interface Named {
  name: string;
  command: string;
}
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
  /** The agent named in Settings that runs it, for one that speaks ACP. */
  acp?: string;
  domains: DomainId[];
}

/** A session assigned to domains that its agent no longer lists. */
export interface MissingSession extends SessionKey {
  domains: DomainId[];
}

/** A pane kept for the next run: a session, or a shell in a folder, with its keeper, which may still run it. */
export type OpenPane = ({ kind: "session"; session: SessionKey; chat?: boolean; driven?: boolean; draft?: string; shell?: boolean } | { kind: "shell"; folder: string; name: string | null; host?: string | null; background?: boolean }) & { keeper?: string | null };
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
  /** The agents named in Settings. */
  agents: Named[];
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
  events?: ChatEvent[]; // What a chat pane's agent told, where a terminal's gives `data`.
  pane?: PaneId;
  keeper?: string; // The name the pane's keeper is found again by.
  elsewhere?: boolean; // Another Deck holds the pane's keeper, so none opened here.
  strays?: { keeper: string; folder: string }[]; // Shells whose keepers run with no pane kept for them.
  agent?: Agent; // The agent a shell runs, as typed there.
  light?: boolean; // Whether that agent draws for a light terminal, by its own settings.
  session?: SessionKey;
  data?: string;
  exited?: boolean;
  paths?: (string | null)[];
  ports?: number[]; // The ports a pane serves, lowest first.
  folder?: string;
  prompt?: boolean; // Whether a shell waits at its prompt in the folder asked about.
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

/** A stretch of an edit: where it starts before and after, and its lines, each led by a space, `-` or `+`. */
export interface Hunk {
  old: number;
  new: number;
  lines: string[];
}

/** A tool the agent called, and what came of it. */
export interface ChatStep {
  tool: string; // The agent's own name for it.
  does: "read" | "edit" | "run" | "search" | "fetch" | "agent" | "other";
  title: string;
  state: ChatState;
  took: number | null; // Milliseconds.
  input: string;
  output: string;
  cut?: boolean; // Whether `output` was cut.
  path: string | null;
  line: number | null;
  hunks?: Hunk[];
  agent?: string; // The sub-agent it handed work to, where that keeps a record of its own.
  asked?: { question: string; answer: string[] }[]; // The questions it put to the person, each answered once known.
  pictures?: number; // How many pictures it answered with, such as a screenshot.
}

export type ChatState = "pending" | "running" | "done" | "failed";

/** One row of a chat, as the core's `chat` tells it. `at` is in milliseconds since 1970. */
export type ChatItem = { id: string; within?: string; at?: number } & (
  | { row: "said"; by: "you" | "agent"; text: string; pictures?: number }
  | { row: "thought"; text: string; took: number | null }
  | ({ row: "step" } & ChatStep)
  | { row: "note"; note: "compacted" | "stopped" | "failed" | "elsewhere" | "limit" | "restored"; text?: string }
  | { row: "tasks"; tasks: { text: string; state: ChatState }[] }
);

/** Something the agent waits for the person to answer: leave to use a tool, questions with choices, or a plan to approve. */
export type ChatAsk = { id: string; step: string | null } & (
  | { ask: "allow"; tool: string; what: string; always: string | null }
  | { ask: "question"; questions: ChatQuestion[] }
  | { ask: "plan"; plan: string }
);

/** One of the agent's questions: its choices, whether several may be taken, and whether the person may answer in words of their own. */
export interface ChatQuestion {
  text: string;
  choices: { label: string; detail: string }[];
  many: boolean;
  other: boolean;
}

/** What the person answers an ask: yes, yes from now on, no with a reason, or what was chosen for each question. */
export type ChatAnswer = { answer: "allow" | "always" } | { answer: "deny"; note: string } | { answer: "choices"; choices: string[][] };

/** What a chat shows next. A record tells rows; the others come from an agent as it works. */
export type ChatEvent = ({ event: "item" } & ChatItem) | { event: "more"; id: string; text: string } | ({ event: "ask" } & ChatAsk) | { event: "turn"; failed: boolean } | ({ event: "facts" } & ChatFacts);

/** A picture in a message: its media type and its bytes in base64. */
export interface Picture {
  kind: string;
  data: string;
}

/** Something of an agent a person may change, such as its model, with the value in use once the agent says. */
export interface ChatSetting {
  name: string;
  label: string;
  now: string | null;
  choices: { value: string; label: string; detail: string }[];
}

/** A command of the agent's own, typed after a `/`, with what it takes after its name. */
export interface ChatCommand {
  name: string;
  hint: string;
  detail: string;
}

/** What an agent that runs says of itself, as far as that is new. */
export interface ChatFacts {
  settings?: ChatSetting[];
  commands?: ChatCommand[];
  context?: { used: number; window: number }; // How full its context is, in tokens.
  jobs?: ChatJob[]; // What it runs in the background, every one told.
}

/** Work an agent runs in the background, which the person may stop. */
export interface ChatJob {
  id: string;
  title: string;
  does: ChatStep["does"];
}

/** The answer to a "chat" request: what a stretch of a record tells, and where the stretch lies in it, in bytes. */
export interface ChatReply {
  events: ChatEvent[];
  from: number;
  turn: number;
  to: number;
  /** The picture that was asked for, where one was. */
  picture?: Picture;
}

/** A file or folder another program asked the window to show. */
export interface Target {
  path: string;
  line: number | null;
  column: number | null;
}
