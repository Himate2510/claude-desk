import type { Tok } from "./api.js";
import { esc } from "./markdown.js";

export const fmt = (n: number | undefined | null): string => (n ?? 0).toLocaleString("en-US");
export const usd = (n: number | undefined | null): string => (n == null ? "—" : "$" + n.toFixed(n < 1 ? 4 : 2));
export const total = (t: Tok): number => t.input + t.output + t.cacheRead + t.cacheWrite;
export const hitPct = (t: Tok): string => {
  const denom = t.input + t.cacheRead + t.cacheWrite;
  return denom ? ((t.cacheRead / denom) * 100).toFixed(1) + "%" : "—";
};
export const shortModel = (m: string): string => m.replace(/^claude-/, "");
export const secs = (ms: number): string => (ms / 1000).toFixed(ms < 10000 ? 2 : 1) + "s";
export const base = (p: string): string => p.split(/[\\/]/).filter(Boolean).pop() ?? p;

export function table(head: string[], rows: (string | number)[][], rawCols: number[] = []): string {
  const cell = (c: string | number, j: number) => `<td>${rawCols.includes(j) ? c : esc(String(c))}</td>`;
  return `<table><thead><tr>${head.map((h) => `<th>${h}</th>`).join("")}</tr></thead><tbody>${
    rows.map((r) => `<tr>${r.map(cell).join("")}</tr>`).join("") || `<tr><td colspan="${head.length}" class="muted">No data yet</td></tr>`
  }</tbody></table>`;
}
