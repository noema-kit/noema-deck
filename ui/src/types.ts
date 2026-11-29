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
  domains: DomainId[];
}

/** A session assigned to domains that its agent no longer lists. */
export interface MissingSession extends SessionKey {
  domains: DomainId[];
}

/** A pane kept for the next run: a session, or a shell in a folder, with its keeper, which may still run it. */
export type OpenPane = ({ kind: "session"; session: SessionKey } | { kind: "shell"; folder: string; name: string | null }) & { keeper?: string | null };
export type Direction = "row" | "column";
/** How kept panes tile: a pane by its place in `open`, or a split of parts. */
export type Layout = number | { dir: Direction; items: Layout[]; sizes: number[] };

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
