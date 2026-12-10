// Custom dropdown that replaces a native <select> (whose popup the OS draws and CSS can't style).
// The <select> stays in the DOM as the source of truth, so existing code keeps working:
// set `select.value` then dispatch a "change" event and the menu follows.

const CHEVRON = '<svg viewBox="0 0 12 12" width="12" height="12" aria-hidden="true"><path d="M2.5 4.5 6 8l3.5-3.5" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/></svg>';
const CHECK = '<svg viewBox="0 0 12 12" width="12" height="12" aria-hidden="true"><path d="m2.5 6.5 2.3 2.3L9.5 3.8" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></svg>';

export function enhanceSelect(sel: HTMLSelectElement): void {
  const wrap = document.createElement("div");
  wrap.className = "dd";
  const btn = document.createElement("button");
  btn.type = "button";
  btn.className = "dd-btn";
  btn.setAttribute("aria-haspopup", "listbox");
  btn.setAttribute("aria-expanded", "false");
  const menu = document.createElement("div");
  menu.className = "dd-menu";
  menu.setAttribute("role", "listbox");
  wrap.append(btn, menu);
  sel.after(wrap);
  sel.hidden = true;
  document.querySelector<HTMLLabelElement>(`label[for="${sel.id}"]`)?.addEventListener("click", () => btn.focus());

  let active = 0;
  const opts = () => Array.from(sel.options);

  const sync = () => {
    const cur = opts().find((o) => o.value === sel.value) ?? opts()[0];
    btn.innerHTML = `<span class="dd-val">${cur?.textContent ?? ""}</span>${CHEVRON}`;
    menu.innerHTML = opts().map((o, i) =>
      `<div class="dd-opt${o.value === sel.value ? " on" : ""}${i === active ? " act" : ""}" role="option" data-i="${i}" aria-selected="${o.value === sel.value}"><span>${o.textContent}</span>${o.value === sel.value ? CHECK : ""}</div>`).join("");
  };
  const open = (v: boolean) => {
    wrap.classList.toggle("open", v);
    btn.setAttribute("aria-expanded", String(v));
    if (v) { active = Math.max(0, opts().findIndex((o) => o.value === sel.value)); sync(); }
  };
  const choose = (i: number) => {
    const o = opts()[i];
    if (!o) return;
    sel.value = o.value;
    sel.dispatchEvent(new Event("change"));
    open(false);
    btn.focus();
  };

  btn.addEventListener("click", () => open(!wrap.classList.contains("open")));
  menu.addEventListener("mousedown", (e) => e.preventDefault());
  menu.addEventListener("click", (e) => { const o = (e.target as HTMLElement).closest<HTMLElement>(".dd-opt"); if (o) choose(+o.dataset.i!); });
  btn.addEventListener("keydown", (e) => {
    const isOpen = wrap.classList.contains("open");
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      if (!isOpen) return open(true);
      active = (active + (e.key === "ArrowDown" ? 1 : opts().length - 1)) % opts().length;
      sync();
    } else if (e.key === "Enter" || e.key === " ") {
      if (isOpen) { e.preventDefault(); choose(active); }
    } else if (e.key === "Escape" && isOpen) { e.preventDefault(); open(false); }
  });
  document.addEventListener("mousedown", (e) => { if (!wrap.contains(e.target as Node)) open(false); });
  btn.addEventListener("blur", () => setTimeout(() => !wrap.contains(document.activeElement) && open(false), 0));
  sel.addEventListener("change", sync);
  sync();
}
