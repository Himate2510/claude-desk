import { invoke, type Tok } from "./api.js";
import { base, fmt, hitPct, shortModel, table, total, usd, secs } from "./format.js";
import { esc } from "./markdown.js";

const $ = (id: string) => document.getElementById(id)!;
const tile = (k: string, v: string) => `<div class="tile"><div class="k">${k}</div><div class="v" title="${esc(v)}">${esc(v)}</div></div>`;
const tokTiles = (t: Tok) =>
  tile("Input", fmt(t.input)) + tile("Output", fmt(t.output)) + tile("Cache read", fmt(t.cacheRead)) +
  tile("Cache write", fmt(t.cacheWrite)) + tile("Total", fmt(total(t))) + tile("Cache hit", hitPct(t));
const zero: Tok = { input: 0, output: 0, cacheRead: 0, cacheWrite: 0, turns: 0 };

export interface LastRun { numTurns: number; durationMs: number; durationApiMs: number; totalCostUsd: number }

export class Telemetry {
  sessionId = "";
  lastRun: LastRun | null = null;
  private timer = 0;

  refreshSoon(): void {
    clearTimeout(this.timer);
    this.timer = window.setTimeout(() => void this.refresh(), 200);
  }

  async refresh(): Promise<void> {
    $("d-session").textContent = this.sessionId ? this.sessionId.slice(0, 8) : "no session";
    const [s, h] = await Promise.all([
      this.sessionId ? invoke<any>("session_stats", { sessionId: this.sessionId }) : Promise.resolve(null),
      invoke<any>("usage_summary"),
    ]);
    const t: Tok = s?.total ?? zero;
    $("tiles").innerHTML = tokTiles(t);
    const sub: Tok = s?.subagents ?? zero;
    const lr = this.lastRun;
    $("session-meta").innerHTML =
      `${fmt(t.turns)} assistant messages (${fmt(sub.turns)} from subagents, ${fmt(total(sub))} tokens)` +
      (lr ? `<br>Last run: ${lr.numTurns} turns · ${secs(lr.durationMs)} · API ${secs(lr.durationApiMs)}` : "");
    $("value").innerHTML = `<div class="k">API-Equivalent Value Covered by Pro</div><div class="v">${usd(s?.totalCostUsd ?? 0)}</div>`;

    $("models").innerHTML = table(["Model", "In", "Out", "Cache R", "Cache W", "Value"],
      (s?.byModel ?? []).map((m: any) => [shortModel(m.model || "?"), fmt(m.input), fmt(m.output), fmt(m.cacheRead), fmt(m.cacheWrite), usd(m.costUsd)]));

    $("turns").innerHTML = table(["#", "Model", "In", "Out", "CR", "CW"],
      (s?.turns ?? []).map((r: any, i: number) => [
        `${i + 1}${r.sub ? '<span class="badge">sub</span>' : ""}`, shortModel(r.model || "?"), fmt(r.input), fmt(r.output), fmt(r.cacheRead), fmt(r.cacheWrite),
      ]), [0]);

    const mk = (label: string, t: Tok, cost: number) =>
      `<div class="tile"><div class="k">${label}</div><div class="v">${fmt(total(t))}</div><div class="muted tiny">${fmt(t.turns)} msgs · ${usd(cost)} value</div></div>`;
    $("hist-tiles").innerHTML = mk("Today", h.today ?? zero, h.todayCostUsd) + mk("All time", h.allTime ?? zero, h.allTimeCostUsd);
    const row = (name: string, t: Tok) => [name, fmt(t.input), fmt(t.output), fmt(t.cacheRead), fmt(t.cacheWrite)];
    const head = (k: string) => [k, "In", "Out", "CR", "CW"];
    $("by-day").innerHTML = table(head("Day"), h.byDay.map((d: any) => row(d.day, d)));
    $("by-project").innerHTML = table(head("Project"), h.byProject.map((p: any) => row(base(p.project || "?"), p)));
    $("by-model").innerHTML = table(head("Model"), h.byModel.map((m: any) => row(shortModel(m.model || "?"), m)));
  }
}
