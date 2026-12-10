export type ThemeMode = "dark" | "light" | "system";
const ORDER: ThemeMode[] = ["dark", "light", "system"];
const mq = matchMedia("(prefers-color-scheme: dark)");

export function getMode(): ThemeMode {
  const m = localStorage.getItem("cd.theme");
  return m === "dark" || m === "light" || m === "system" ? m : "system";
}

export function applyTheme(mode: ThemeMode = getMode()): void {
  const dark = mode === "dark" || (mode === "system" && mq.matches);
  document.documentElement.dataset.theme = dark ? "dark" : "light";
  const label = document.getElementById("theme-label");
  if (label) label.textContent = mode[0].toUpperCase() + mode.slice(1);
}

export function setMode(m: string): void {
  if (m !== "dark" && m !== "light" && m !== "system") return;
  localStorage.setItem("cd.theme", m);
  applyTheme(m);
}

export function cycleTheme(): void {
  const next = ORDER[(ORDER.indexOf(getMode()) + 1) % ORDER.length];
  localStorage.setItem("cd.theme", next);
  applyTheme(next);
}

export function initTheme(): void {
  applyTheme();
  mq.addEventListener("change", () => getMode() === "system" && applyTheme());
  document.getElementById("btn-theme")!.addEventListener("click", cycleTheme);
  addEventListener("keydown", (e) => {
    if ((e.ctrlKey || e.metaKey) && e.shiftKey && e.key.toLowerCase() === "l") {
      e.preventDefault();
      cycleTheme();
    }
  });
}
