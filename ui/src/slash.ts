// "/" command palette. Local commands act on the app; everything else is forwarded to
// `claude -p`, which runs skills, custom commands and built-ins like /advisor, /context.

export interface Cmd { name: string; desc: string; local: boolean }

const LOCAL: Cmd[] = [
  { name: "new", desc: "Start a new chat", local: true },
  { name: "clear", desc: "Clear the view and start a new chat", local: true },
  { name: "model", desc: "Set model: default | sonnet | opus | haiku", local: true },
  { name: "mode", desc: "Permission mode: default | plan | acceptEdits", local: true },
  { name: "theme", desc: "Theme: dark | light | system (no arg cycles)", local: true },
  { name: "stop", desc: "Stop the running generation", local: true },
];

const DESC: Record<string, string> = {
  advisor: "Pick an advisor model, e.g. /advisor opus", context: "Show context window usage", compact: "Summarise the conversation to free context",
  effort: "Set reasoning effort", fast: "Toggle fast mode", init: "Create a CLAUDE.md for this project", usage: "Plan usage and limits",
  "security-review": "Security review of pending changes", "code-review": "Review the current diff", simplify: "Simplify changed code",
  loop: "Run a prompt on an interval", rename: "Rename this session", recap: "Recap this session", goal: "Set a goal for the session",
  mcp: "Manage MCP servers", config: "Settings", insights: "Usage insights", "output-style": "Change output style", verify: "Verify a change works",
  debug: "Debug an issue", run: "Launch and drive the app", batch: "Batch work across the codebase", autocompact: "Auto-compact settings",
  import: "Import from another assistant", "list-agents": "List available agents", "reload-skills": "Reload skills",
};

const FALLBACK = ["advisor", "context", "compact", "effort", "fast", "init", "usage", "security-review", "code-review", "simplify", "loop",
  "rename", "recap", "goal", "mcp", "config", "insights", "output-style", "verify", "debug", "run", "batch", "import", "list-agents"];
// Terminal-only commands that make no sense in `-p` mode.
const TERMINAL_ONLY = new Set(["doctor", "color", "focus", "reload-plugins", "clear", "model", "theme"]);

let remote: string[] = JSON.parse(localStorage.getItem("cd.cmds") ?? "null") ?? FALLBACK;

/** Remember the command list the CLI reports in its `init` event. */
export function setRemoteCommands(list: string[]): void {
  remote = list;
  localStorage.setItem("cd.cmds", JSON.stringify(list));
}

export function allCommands(): Cmd[] {
  const local = new Set(LOCAL.map((c) => c.name));
  const rem = remote.filter((n) => !TERMINAL_ONLY.has(n) && !local.has(n)).map((n) => ({ name: n, desc: DESC[n] ?? (n.includes(":") ? "Skill" : "Command"), local: false }));
  return [...LOCAL, ...rem];
}

export function match(query: string): Cmd[] {
  const q = query.toLowerCase();
  const all = allCommands();
  return [...all.filter((c) => c.name.toLowerCase().startsWith(q)), ...all.filter((c) => !c.name.toLowerCase().startsWith(q) && c.name.toLowerCase().includes(q))].slice(0, 60);
}

export function parse(text: string): { name: string; arg: string } | null {
  const m = text.match(/^\/([\w:.-]+)(?:\s+([\s\S]*))?$/);
  return m ? { name: m[1], arg: (m[2] ?? "").trim() } : null;
}

export const isLocal = (name: string): boolean => LOCAL.some((c) => c.name === name);
