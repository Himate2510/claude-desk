import { invoke, listen, openExternal, type AuthStatus } from "./api.js";
import { Chat } from "./chat.js";
import { base } from "./format.js";
import { esc } from "./markdown.js";
import { Telemetry } from "./telemetry.js";
import { initTheme } from "./theme.js";

const $ = <T extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as T;
const store = {
  get: (k: string, d: string) => localStorage.getItem("cd." + k) ?? d,
  set: (k: string, v: string) => localStorage.setItem("cd." + k, v),
};

initTheme();
const chat = new Chat($("messages"));
const tele = new Telemetry();
let cwd = store.get("cwd", "");
let sessionId = "";
let running = false;
let authed = false;

// ---------- auth ----------
function showAuth(st: AuthStatus): void {
  authed = st.loggedIn && st.oauth;
  $("acct-dot").className = "dot " + (authed ? "ok" : "bad");
  $("acct-title").textContent = authed ? "Claude Pro (OAuth)" : "Not signed in";
  $("acct-sub").textContent = authed ? [st.email, st.subscription, st.authMethod].filter(Boolean).join(" · ") : st.detail;
  $("auth-detail").textContent = st.detail;
  $("auth-modal").hidden = authed;
  if (authed) { $("login-out").hidden = true; $("btn-login").removeAttribute("disabled"); $("login-state").textContent = ""; }
}
async function checkAuth(): Promise<void> {
  $("acct-title").textContent = "Checking…";
  showAuth(await invoke<AuthStatus>("check_auth"));
}
listen<AuthStatus>("auth-changed", showAuth);
listen<{ stream: string; line: string }>("auth-login-output", (p) => {
  const out = $("login-out");
  out.hidden = false;
  out.textContent += p.line + "\n";
  out.scrollTop = out.scrollHeight;
  const url = p.line.match(/https?:\/\/\S+/)?.[0];
  if (url) $("login-state").innerHTML = `Browser didn't open? <a href="#" id="open-login">Open sign-in page</a>`, $("open-login").onclick = (e) => { e.preventDefault(); openExternal(url); };
});
listen("auth-login-finished", () => { $("btn-login").removeAttribute("disabled"); });
$("btn-login").onclick = async () => {
  $("btn-login").setAttribute("disabled", "");
  $("login-out").textContent = "";
  $("login-state").textContent = "Waiting for browser sign-in…";
  try { await invoke("start_login"); } catch (e) { $("login-state").textContent = String(e); $("btn-login").removeAttribute("disabled"); }
};
$("btn-recheck").onclick = () => void checkAuth();
$("btn-check-auth").onclick = () => void checkAuth();

// ---------- settings ----------
const selModel = $<HTMLSelectElement>("sel-model"), selPerm = $<HTMLSelectElement>("sel-perm");
selModel.value = store.get("model", "default"); selPerm.value = store.get("perm", "default");
selModel.onchange = () => store.set("model", selModel.value);
selPerm.onchange = () => store.set("perm", selPerm.value);
function setCwd(p: string): void { cwd = p; store.set("cwd", p); $("cwd").textContent = p; $("cwd").title = p; void loadSessions(); }
$("btn-folder").onclick = async () => { const p = await invoke<string | null>("pick_folder"); if (p) setCwd(p); };
$("btn-drawer").onclick = () => { $("app").classList.toggle("no-drawer"); store.set("drawer", $("app").classList.contains("no-drawer") ? "0" : "1"); };
if (store.get("drawer", "1") === "0") $("app").classList.add("no-drawer");

// ---------- sessions ----------
async function loadSessions(): Promise<void> {
  const all = $<HTMLInputElement>("all-projects").checked;
  const list = await invoke<any[]>("list_sessions", { project: all ? null : cwd, query: $<HTMLInputElement>("search").value });
  $("sessions").innerHTML = list.map((s) =>
    `<button class="sess${s.sessionId === sessionId ? " active" : ""}" data-id="${esc(s.sessionId)}"><span class="t">${esc(s.title || "(untitled)")}</span><span class="m">${esc(base(s.project))} · ${esc(new Date(s.lastTs).toLocaleString())}</span></button>`).join("")
    || '<div class="muted tiny">No sessions found</div>';
}
$("sessions").onclick = async (e) => {
  const b = (e.target as HTMLElement).closest<HTMLElement>(".sess");
  if (!b || running) return;
  const id = b.dataset.id!;
  const data = await invoke<{ project: string; messages: any[] }>("load_session", { sessionId: id });
  if (data.project) setCwd(data.project);
  sessionId = id; tele.sessionId = id; tele.lastRun = null;
  chat.history(data.messages);
  $("title").textContent = b.querySelector(".t")!.textContent ?? "Session";
  void loadSessions(); void tele.refresh();
};
$("search").oninput = () => void loadSessions();
$("all-projects").onchange = () => void loadSessions();
$("btn-new").onclick = () => {
  if (running) return;
  sessionId = ""; tele.sessionId = ""; tele.lastRun = null; chat.clear();
  $("title").textContent = "New chat"; void loadSessions(); void tele.refresh();
};

// ---------- composer ----------
const input = $<HTMLTextAreaElement>("input");
function setRunning(r: boolean): void {
  running = r;
  $("btn-send").hidden = r; $("btn-stop").hidden = !r;
  input.placeholder = r ? "Claude is working…" : "Message Claude…  (Enter to send, Shift+Enter for newline)";
}
async function send(): Promise<void> {
  const prompt = input.value.trim();
  if (!prompt || running) return;
  if (!authed) { await checkAuth(); if (!authed) return; }
  input.value = ""; input.style.height = "auto";
  chat.addUser(prompt); chat.beginTurn();
  if (!sessionId) $("title").textContent = prompt.slice(0, 80);
  setRunning(true);
  try {
    await invoke("send_prompt", { req: { prompt, cwd, session_id: sessionId || null, model: selModel.value, permission_mode: selPerm.value } });
  } catch (e) { chat.notice(String(e), true); setRunning(false); }
}
input.addEventListener("keydown", (e) => { if (e.key === "Enter" && !e.shiftKey && !e.isComposing) { e.preventDefault(); void send(); } });
input.addEventListener("input", () => { input.style.height = "auto"; input.style.height = Math.min(input.scrollHeight, 220) + "px"; });
$("btn-send").onclick = () => void send();
$("btn-stop").onclick = () => void invoke("stop_generation");
document.addEventListener("click", (e) => {
  const a = (e.target as HTMLElement).closest<HTMLAnchorElement>("a[data-ext]");
  if (a) { e.preventDefault(); openExternal(a.href); }
});

// ---------- claude stream ----------
listen<{ runId: string; event: any }>("claude-event", ({ event: ev }) => {
  switch (ev.type) {
    case "stream_event": chat.streamEvent(ev); break;
    case "assistant": case "user": chat.message(ev); break;
  }
});
listen<{ sessionId: string; model: string; tools: string[]; claudeCodeVersion: string }>("claude-init", (i) => {
  sessionId = i.sessionId; tele.sessionId = i.sessionId;
  $("d-session").textContent = `${i.sessionId.slice(0, 8)} · ${i.model} · v${i.claudeCodeVersion} · ${i.tools.length} tools`;
});
listen<any>("claude-result", (r) => {
  tele.lastRun = r;
  chat.footer(r);
  if (r.isError && /log ?in|authenticat|oauth|401|expired/i.test(r.result)) void checkAuth();
});
listen<{ code: number | null; stderr: string }>("claude-done", (d) => {
  setRunning(false);
  if (d.code && d.stderr.trim()) { chat.notice(d.stderr.trim(), true); if (/log ?in|authenticat|oauth|401/i.test(d.stderr)) void checkAuth(); }
  void loadSessions(); tele.refreshSoon();
});
listen("usage-updated", () => tele.refreshSoon());
listen<{ scanning: boolean; parsed?: number }>("scan-status", (s) => {
  $("scan").textContent = s.scanning ? "Scanning ~/.claude/projects…" : `History indexed${s.parsed ? ` (${s.parsed} files updated)` : ""}`;
  if (!s.scanning) void loadSessions();
});

// ---------- boot ----------
void (async () => {
  if (!cwd) cwd = await invoke<string>("home_dir");
  setCwd(cwd);
  void tele.refresh();
  await checkAuth();
})();
