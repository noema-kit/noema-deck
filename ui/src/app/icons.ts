// The icons the page draws, and the agents: what each is called, its logo,
// and a control to choose one.

import { el, svg } from "../shared/dom";
import type { Agent } from "../shared/types";

// Icons are drawn here, sixteen units square, so a button needs no word.
export const ICONS = {
  close: "M4 4l8 8M12 4l-8 8",
  right: "M2.5 3.5h11v9h-11zM8 3.5v9",
  down: "M2.5 3.5h11v9h-11zM2.5 8h11",
  again: "M12.4 8.6a4.5 4.5 0 1 1-1.2-3.7M12.6 2.6v2.7H9.9",
  locate: "M8 14s4-3.6 4-7a4 4 0 0 0-8 0c0 3.4 4 7 4 7zM8 8.4a1.4 1.4 0 1 0 0-2.8 1.4 1.4 0 0 0 0 2.8z",
  add: "M8 3.5v9M3.5 8h9",
  fold: "M4.5 6.2l3.5 3.6 3.5-3.6",
  previous: "M4.5 9.8L8 6.2l3.5 3.6",
  back: "M9.8 4.5L6.2 8l3.6 3.5",
  next: "M6.2 4.5L9.8 8l-3.6 3.5",
  unfoldAll: "M5 6l3-3 3 3M5 10l3 3 3-3",
  folder: "M2 4.6c0-.6.4-1.1 1-1.1h3.2l1.5 1.6H13c.6 0 1 .4 1 1v6.3c0 .6-.4 1.1-1 1.1H3c-.6 0-1-.5-1-1.1z",
  folderOpen: "M2 12.4V4.6c0-.6.4-1.1 1-1.1h3.2l1.5 1.6H12c.6 0 1 .4 1 1v1.1M2 12.4l1.6-4.7c.1-.4.5-.7 1-.7h9.1c.5 0 .8.5.7 1l-1.3 4.4H2z",
  shell: "M4 3h8a2 2 0 0 1 2 2v6a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2zM5 6.5L6.8 8 5 9.5M8.5 10H11",
  foldAll: "M5 3l3 3 3-3M5 13l3-3 3 3",
  file: "M4.5 2.5h4.6l2.9 2.9v8.1h-7.5zM9 2.5v3h3",
  outside: "M9.5 2.5h4v4M13.5 2.5L8 8M11.5 9.5v3c0 .6-.4 1-1 1h-7c-.6 0-1-.4-1-1v-7c0-.6.4-1 1-1h3",
  changes: "M3.5 2.5h9v11h-9zM8 5v4M6 7h4M6 11h4",
  web: "M8 2.5a5.5 5.5 0 1 0 0 11 5.5 5.5 0 0 0 0-11zM2.5 8h11M8 2.5c1.6 1.6 2.2 3.4 2.2 5.5S9.6 11.9 8 13.5C6.4 11.9 5.8 10.1 5.8 8S6.4 4.1 8 2.5z",
  eye: "M1.8 8s2.3-4.3 6.2-4.3S14.2 8 14.2 8s-2.3 4.3-6.2 4.3S1.8 8 1.8 8zM8 9.8a1.8 1.8 0 1 0 0-3.6 1.8 1.8 0 0 0 0 3.6z",
  code: "M5.5 4.5L2 8l3.5 3.5M10.5 4.5L14 8l-3.5 3.5M9 3l-2 10",
  diff: "M5 2.5v7M5 9.5a1.8 1.8 0 1 0 0 3.6 1.8 1.8 0 0 0 0-3.6zM11 6.5a1.8 1.8 0 1 0 0-3.6 1.8 1.8 0 0 0 0 3.6zM11 6.5c0 2.4-2.2 3.2-6 3.2",
  outline: "M3 4h.01M3 8h.01M3 12h.01M6 4h7M6 8h7M6 12h7",
  host: "M3.4 2.8h9.2c.8 0 1.4.6 1.4 1.4v1.6c0 .8-.6 1.4-1.4 1.4H3.4c-.8 0-1.4-.6-1.4-1.4V4.2c0-.8.6-1.4 1.4-1.4zM3.4 8.8h9.2c.8 0 1.4.6 1.4 1.4v1.6c0 .8-.6 1.4-1.4 1.4H3.4c-.8 0-1.4-.6-1.4-1.4v-1.6c0-.8.6-1.4 1.4-1.4zM4.6 5h.1M4.6 11h.1",
  monitor: "M1.8 8.5h2.6l1.7-4.5 3 8 1.7-3.5h3.4",
  edit: "M3 13l.6-2.9 7.1-7.1a1.4 1.4 0 0 1 2 0l.3.3a1.4 1.4 0 0 1 0 2L5.9 12.4zM9.5 4.2l2.3 2.3",
  trash: "M3 4.5h10M6.4 4.5V3.3c0-.4.4-.8.8-.8h1.6c.4 0 .8.4.8.8v1.2M4.4 4.5l.5 8c0 .6.5 1 1.1 1h4c.6 0 1.1-.4 1.1-1l.5-8M6.8 7v4M9.2 7v4",
  more: "M3.5 8h.01M8 8h.01M12.5 8h.01",
  chat: "M3.2 3h9.6c.7 0 1.2.5 1.2 1.2v6c0 .7-.5 1.2-1.2 1.2H7.4L4.6 13.8v-2.4H3.2c-.7 0-1.2-.5-1.2-1.2v-6C2 3.5 2.5 3 3.2 3z",
  search: "M7 11.5a4.5 4.5 0 1 0 0-9 4.5 4.5 0 0 0 0 9zM10.3 10.3l3.2 3.2",
  thought: "M6 10.6a3.8 3.8 0 1 1 4 0v1.3H6zM6.6 14h2.8",
  send: "M8 13V3.5M4 7.5l4-4 4 4",
  copy: "M6 6h7v7.5H6zM10 6V3.5H3V11h3",
  check: "M3.5 8.4l2.9 2.9 6.1-6.6",
  lock: "M4.5 7.5h7c.6 0 1 .4 1 1v4c0 .6-.4 1-1 1h-7c-.6 0-1-.4-1-1v-4c0-.6.4-1 1-1zM5.5 7.5v-2a2.5 2.5 0 0 1 5 0v2",
  fork: "M2.5 8h3.2c2.6 0 3.4-4.2 7.3-4.2M5.7 8c2.6 0 3.4 4.2 7.3 4.2M11.2 2l1.8 1.8-1.8 1.8M11.2 10.4l1.8 1.8-1.8 1.8",
  stop: "M4.8 4.8h6.4v6.4H4.8z",
};

/** The agents a session can run in, by the name the core uses. */
export const AGENTS: Record<Agent, string> = { claude: "Claude Code", codex: "Codex", antigravity: "Antigravity", acp: "ACP agent" };
/** What a session's agent is called: the name given in Settings, for an agent that speaks ACP. */
export const agentName = (session: { agent?: Agent | null; acp?: string }) => session.acp ?? AGENTS[session.agent!];

// Each agent's logo on a 24-unit square, from Simple Icons (CC0). Antigravity's
// is in colour, so the page holds it once as `#logo-antigravity`. The marks
// belong to Anthropic, OpenAI and Google.
const LOGOS: Partial<Record<Agent, string>> = {
  claude: "m4.7144 15.9555 4.7174-2.6471.079-.2307-.079-.1275h-.2307l-.7893-.0486-2.6956-.0729-2.3375-.0971-2.2646-.1214-.5707-.1215-.5343-.7042.0546-.3522.4797-.3218.686.0608 1.5179.1032 2.2767.1578 1.6514.0972 2.4468.255h.3886l.0546-.1579-.1336-.0971-.1032-.0972L6.973 9.8356l-2.55-1.6879-1.3356-.9714-.7225-.4918-.3643-.4614-.1578-1.0078.6557-.7225.8803.0607.2246.0607.8925.686 1.9064 1.4754 2.4893 1.8336.3643.3035.1457-.1032.0182-.0728-.164-.2733-1.3539-2.4467-1.445-2.4893-.6435-1.032-.17-.6194c-.0607-.255-.1032-.4674-.1032-.7285L6.287.1335 6.6997 0l.9957.1336.419.3642.6192 1.4147 1.0018 2.2282 1.5543 3.0296.4553.8985.2429.8318.091.255h.1579v-.1457l.1275-1.706.2368-2.0947.2307-2.6957.0789-.7589.3764-.9107.7468-.4918.5828.2793.4797.686-.0668.4433-.2853 1.8517-.5586 2.9021-.3643 1.9429h.2125l.2429-.2429.9835-1.3053 1.6514-2.0643.7286-.8196.85-.9046.5464-.4311h1.0321l.759 1.1293-.34 1.1657-1.0625 1.3478-.8804 1.1414-1.2628 1.7-.7893 1.36.0729.1093.1882-.0183 2.8535-.607 1.5421-.2794 1.8396-.3157.8318.3886.091.3946-.3278.8075-1.967.4857-2.3072.4614-3.4364.8136-.0425.0304.0486.0607 1.5482.1457.6618.0364h1.621l3.0175.2247.7892.522.4736.6376-.079.4857-1.2142.6193-1.6393-.3886-3.825-.9107-1.3113-.3279h-.1822v.1093l1.0929 1.0686 2.0035 1.8092 2.5075 2.3314.1275.5768-.3218.4554-.34-.0486-2.2039-1.6575-.85-.7468-1.9246-1.621h-.1275v.17l.4432.6496 2.3436 3.5214.1214 1.0807-.17.3521-.6071.2125-.6679-.1214-1.3721-1.9246L14.38 17.959l-1.1414-1.9428-.1397.079-.674 7.2552-.3156.3703-.7286.2793-.6071-.4614-.3218-.7468.3218-1.4753.3886-1.9246.3157-1.53.2853-1.9004.17-.6314-.0121-.0425-.1397.0182-1.4328 1.9672-2.1796 2.9446-1.7243 1.8456-.4128.164-.7164-.3704.0667-.6618.4008-.5889 2.386-3.0357 1.4389-1.882.929-1.0868-.0062-.1579h-.0546l-6.3385 4.1164-1.1293.1457-.4857-.4554.0608-.7467.2307-.2429 1.9064-1.3114Z",
  codex: "M22.2819 9.8211a5.9847 5.9847 0 0 0-.5157-4.9108 6.0462 6.0462 0 0 0-6.5098-2.9A6.0651 6.0651 0 0 0 4.9807 4.1818a5.9847 5.9847 0 0 0-3.9977 2.9 6.0462 6.0462 0 0 0 .7427 7.0966 5.98 5.98 0 0 0 .511 4.9107 6.051 6.051 0 0 0 6.5146 2.9001A5.9847 5.9847 0 0 0 13.2599 24a6.0557 6.0557 0 0 0 5.7718-4.2058 5.9894 5.9894 0 0 0 3.9977-2.9001 6.0557 6.0557 0 0 0-.7475-7.0729zm-9.022 12.6081a4.4755 4.4755 0 0 1-2.8764-1.0408l.1419-.0804 4.7783-2.7582a.7948.7948 0 0 0 .3927-.6813v-6.7369l2.02 1.1686a.071.071 0 0 1 .038.052v5.5826a4.504 4.504 0 0 1-4.4945 4.4944zm-9.6607-4.1254a4.4708 4.4708 0 0 1-.5346-3.0137l.142.0852 4.783 2.7582a.7712.7712 0 0 0 .7806 0l5.8428-3.3685v2.3324a.0804.0804 0 0 1-.0332.0615L9.74 19.9502a4.4992 4.4992 0 0 1-6.1408-1.6464zM2.3408 7.8956a4.485 4.485 0 0 1 2.3655-1.9728V11.6a.7664.7664 0 0 0 .3879.6765l5.8144 3.3543-2.0201 1.1685a.0757.0757 0 0 1-.071 0l-4.8303-2.7865A4.504 4.504 0 0 1 2.3408 7.872zm16.5963 3.8558L13.1038 8.364 15.1192 7.2a.0757.0757 0 0 1 .071 0l4.8303 2.7913a4.4944 4.4944 0 0 1-.6765 8.1042v-5.6772a.79.79 0 0 0-.407-.667zm2.0107-3.0231l-.142-.0852-4.7735-2.7818a.7759.7759 0 0 0-.7854 0L9.409 9.2297V6.8974a.0662.0662 0 0 1 .0284-.0615l4.8303-2.7866a4.4992 4.4992 0 0 1 6.6802 4.66zM8.3065 12.863l-2.02-1.1638a.0804.0804 0 0 1-.038-.0567V6.0742a4.4992 4.4992 0 0 1 7.3757-3.4537l-.142.0805L8.704 5.459a.7948.7948 0 0 0-.3927.6813zm1.0976-2.3654l2.602-1.4998 2.6069 1.4998v2.9994l-2.5974 1.4997-2.6067-1.4997Z",
};

/** An agent to choose: one Deck knows, one named in Settings by `acp`, or every agent when null. */
export type Chosen = { agent: Agent | null; acp?: string };

/**
 * Fills a segmented control with a button per agent, the `chosen` one on, and
 * first a button for every agent when `all` names it. With `named`, the agents
 * named in Settings each have one in place of one for them all. `pick` gets
 * what was clicked.
 */
export function agentChoice(box: HTMLElement, chosen: Chosen, pick: (chosen: Chosen) => void, all?: string, only?: Agent, named?: string[]) {
  const known = (Object.keys(AGENTS) as Agent[]).filter((agent) => !named || agent !== "acp");
  const choices: Chosen[] = [...(all ? [{ agent: null }] : []), ...known.map((agent) => ({ agent })), ...(named ?? []).map((acp) => ({ agent: "acp" as const, acp }))];
  box.replaceChildren(...choices.map((choice) => {
    const option = el("button", { type: "button" }, ...(choice.agent ? [agentMark(choice.agent)] : []), choice.agent ? agentName(choice) : all!);
    const on = choice.agent === chosen.agent && choice.acp === chosen.acp;
    option.classList.toggle("on", on);
    option.setAttribute("aria-pressed", String(on));
    // With `only`, the others cannot be chosen, and say why under the pointer.
    option.disabled = Boolean(only) && choice.agent !== only;
    if (option.disabled) option.title = `On a host, Deck starts ${AGENTS[only!]} sessions for now`;
    option.addEventListener("click", () => {
      agentChoice(box, choice, pick, all, only, named);
      pick(choice);
    });
    return option;
  }));
}

/** The logo of the agent a session runs in, or a terminal window for a shell, a machine for one on a host. */
export function agentMark(agent?: Agent, host?: string) {
  if (agent === "acp") {
    const mark = icon("chat");
    mark.classList.add("agent", "acp");
    return mark;
  }
  const artwork = agent && document.getElementById(`logo-${agent}`);
  const logo = agent && LOGOS[agent];
  if (!agent || (!artwork && !logo)) {
    const mark = icon(host ? "host" : "shell");
    mark.classList.add("agent", "shell");
    return mark;
  }
  const mark = svg("svg", { viewBox: "0 0 24 24" });
  mark.append(artwork ? svg("use", { href: `#${artwork.id}` }) : svg("path", { d: logo! }));
  mark.classList.add("agent", "logo", agent);
  return mark;
}

export function icon(name: keyof typeof ICONS) {
  const drawn = svg("svg", { viewBox: "0 0 16 16" });
  drawn.append(svg("path", { d: ICONS[name] }));
  if (name === "more") drawn.classList.add("dots");
  return drawn;
}
