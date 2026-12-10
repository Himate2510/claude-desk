import { esc, renderMarkdown } from "./markdown.js";
import { secs, usd } from "./format.js";

type Json = Record<string, any>;
interface Block { kind: "text" | "thinking" | "tool"; el: HTMLElement; raw: string; toolId?: string; dirty?: boolean }
interface Card { el: HTMLDetailsElement; sub: HTMLElement; result: HTMLElement; stat: HTMLElement; sum: HTMLElement; body: HTMLElement; name: string }

const trunc = (s: string, n: number) => (s.length > n ? s.slice(0, n) + "\n… (" + (s.length - n) + " more chars)" : s);
const h = (tag: string, cls = "", html = ""): HTMLElement => { const e = document.createElement(tag); if (cls) e.className = cls; if (html) e.innerHTML = html; return e; };

function diffHtml(oldS: string, newS: string): string {
  const del = oldS ? oldS.split("\n").map((l) => `<span class="l del">- ${esc(l)}</span>`) : [];
  const add = newS ? newS.split("\n").map((l) => `<span class="l add">+ ${esc(l)}</span>`) : [];
  return del.concat(add).join("");
}

function summarize(name: string, i: Json): string {
  const v = i.file_path ?? i.path ?? i.command ?? i.pattern ?? i.description ?? i.url ?? i.query ?? i.prompt ?? "";
  return String(v).split("\n")[0].slice(0, 160) || (name === "TodoWrite" ? `${(i.todos ?? []).length} items` : "");
}

function toolBodyHtml(name: string, i: Json): string {
  const lbl = (s: string) => `<div class="lbl">${s}</div>`;
  switch (name) {
    case "Bash": return `${i.description ? `<div class="muted">${esc(i.description)}</div>` : ""}<pre>$ ${esc(i.command ?? "")}</pre>`;
    case "Edit": return `${lbl(esc(i.file_path ?? ""))}<pre class="diff">${diffHtml(i.old_string ?? "", i.new_string ?? "")}</pre>`;
    case "MultiEdit": return lbl(esc(i.file_path ?? "")) + (i.edits ?? []).map((e: Json) => `<pre class="diff">${diffHtml(e.old_string ?? "", e.new_string ?? "")}</pre>`).join("");
    case "Write": return `${lbl(esc(i.file_path ?? ""))}<pre class="diff">${diffHtml("", trunc(String(i.content ?? ""), 6000))}</pre>`;
    case "Read": return `${lbl(esc(i.file_path ?? ""))}${i.offset || i.limit ? `<div class="muted">offset ${i.offset ?? 0}, limit ${i.limit ?? "all"}</div>` : ""}`;
    case "TodoWrite": return `<ul class="todo">${(i.todos ?? []).map((t: Json) => `<li class="${esc(t.status ?? "")}">${esc(t.content ?? "")}</li>`).join("")}</ul>`;
    case "Task": case "Agent": return `<div class="muted">${esc(i.description ?? "")}</div><pre>${esc(trunc(String(i.prompt ?? ""), 4000))}</pre>`;
    default: return `<pre>${esc(trunc(JSON.stringify(i, null, 2), 6000))}</pre>`;
  }
}

export class Chat {
  private cur: HTMLElement | null = null;
  private blocks = new Map<string, Block>();
  private cards = new Map<string, Card>();
  private streamed = new Set<string>();
  private raf = 0;
  private hasContent = false;

  constructor(private root: HTMLElement) {
    this.clear();
    root.addEventListener("click", (e) => {
      const t = e.target as HTMLElement;
      if (t.dataset.copy) {
        const code = t.closest("pre.code")?.querySelector("code")?.textContent ?? "";
        void navigator.clipboard.writeText(code);
        t.textContent = "Copied";
        setTimeout(() => (t.textContent = "Copy"), 1200);
      }
    });
  }

  clear(): void {
    this.root.innerHTML = '<div class="empty">Start a conversation, or pick a past session on the left.</div>';
    this.cur = null; this.blocks.clear(); this.cards.clear(); this.streamed.clear();
  }

  private nearBottom(): boolean { return this.root.scrollHeight - this.root.scrollTop - this.root.clientHeight < 120; }
  private scroll(stick: boolean): void { if (stick) this.root.scrollTop = this.root.scrollHeight; }
  private append(el: HTMLElement, into?: HTMLElement): void {
    if (!el.classList.contains("typing") && !el.classList.contains("runfoot") && !el.classList.contains("notice")) { this.clearTyping(); this.hasContent = true; }
    const stick = this.nearBottom();
    this.root.querySelector(".empty")?.remove();
    (into ?? this.root).appendChild(el);
    this.scroll(stick);
  }

  addUser(text: string): void {
    this.append(h("div", "user", esc(text)));
    this.cur = null;
  }

  beginTurn(): HTMLElement {
    this.cur = h("div", "turn");
    this.append(this.cur);
    this.hasContent = false;
    return this.cur;
  }

  /** Bouncing dots shown until the first block of the reply arrives. */
  showTyping(): void {
    const t = this.cur ?? this.beginTurn();
    if (!t.querySelector(":scope > .typing")) this.append(h("div", "typing", "<i></i><i></i><i></i>"), t);
  }
  private clearTyping(): void { this.cur?.querySelector(":scope > .typing")?.remove(); }

  endRun(): void { this.clearTyping(); }

  private container(parent?: string | null): HTMLElement {
    if (parent) { const c = this.cards.get(parent); if (c) return c.sub; }
    return this.cur ?? this.beginTurn();
  }

  private scheduleRender(): void {
    if (this.raf) return;
    this.raf = requestAnimationFrame(() => {
      this.raf = 0;
      const stick = this.nearBottom();
      for (const b of this.blocks.values()) {
        if (!b.dirty) continue;
        b.dirty = false;
        if (b.kind === "text") b.el.innerHTML = renderMarkdown(b.raw);
        else if (b.kind === "thinking") b.el.querySelector(".tb")!.textContent = b.raw;
      }
      this.scroll(stick);
    });
  }

  private makeCard(id: string, name: string, input: Json, into: HTMLElement): Card {
    const el = document.createElement("details");
    el.className = "tool";
    el.innerHTML = `<summary><span class="tname"></span><span class="tsum"></span><span class="tstat">running…</span></summary><div class="tbody"><div class="inp"></div><div class="tres"></div><div class="sub"></div></div>`;
    el.querySelector(".tname")!.textContent = name;
    const card: Card = {
      el, name, sub: el.querySelector(".sub")!, result: el.querySelector(".tres")!, stat: el.querySelector(".tstat")!,
      sum: el.querySelector(".tsum")!, body: el.querySelector(".inp")!,
    };
    this.cards.set(id, card);
    this.fillCard(card, input);
    this.append(el, into);
    return card;
  }

  private fillCard(c: Card, input: Json): void {
    c.sum.textContent = summarize(c.name, input);
    c.body.innerHTML = toolBodyHtml(c.name, input);
  }

  /** Live stream events (`--include-partial-messages`). */
  streamEvent(ev: Json): void {
    const e = ev.event as Json;
    const parent: string | null = ev.parent_tool_use_id ?? null;
    const mid: string = ev.api_message_id ?? e.message?.id ?? "";
    const key = (idx: number) => `${mid}:${idx}`;
    switch (e.type) {
      case "message_start": this.streamed.add(mid); break;
      case "content_block_start": {
        const cb = e.content_block as Json;
        const into = this.container(parent);
        const stick = this.nearBottom();
        if (cb.type === "text") {
          const el = h("div", "md cursor");
          this.append(el, into);
          this.blocks.set(key(e.index), { kind: "text", el, raw: cb.text ?? "" });
        } else if (cb.type === "thinking") {
          const el = document.createElement("details");
          el.className = "think";
          el.innerHTML = `<summary>Thinking…</summary><div class="tb"></div>`;
          this.append(el, into);
          this.blocks.set(key(e.index), { kind: "thinking", el, raw: cb.thinking ?? "" });
        } else if (cb.type === "tool_use") {
          this.makeCard(cb.id, cb.name, cb.input ?? {}, into);
          this.blocks.set(key(e.index), { kind: "tool", el: into, raw: "", toolId: cb.id });
        }
        this.scroll(stick);
        break;
      }
      case "content_block_delta": {
        const b = this.blocks.get(key(e.index));
        if (!b) break;
        const d = e.delta as Json;
        if (d.type === "text_delta") b.raw += d.text;
        else if (d.type === "thinking_delta") b.raw += d.thinking;
        else if (d.type === "input_json_delta") b.raw += d.partial_json;
        if (b.kind !== "tool") { b.dirty = true; this.scheduleRender(); }
        break;
      }
      case "content_block_stop": {
        const b = this.blocks.get(key(e.index));
        if (!b) break;
        b.dirty = true;
        if (b.kind === "text") { b.el.classList.remove("cursor"); }
        if (b.kind === "thinking") b.el.querySelector("summary")!.textContent = "Thought";
        if (b.kind === "tool" && b.toolId) {
          try { const c = this.cards.get(b.toolId); if (c) this.fillCard(c, b.raw ? JSON.parse(b.raw) : {}); } catch { /* final input arrives in the assistant event */ }
        }
        this.scheduleRender();
        break;
      }
    }
  }

  /** Complete messages: live `assistant`/`user` events and replayed history. */
  message(ev: Json): void {
    const msg = ev.message as Json | undefined;
    if (!msg) return;
    const parent: string | null = ev.parent_tool_use_id ?? null;
    if (ev.type === "assistant") {
      const streamed = this.streamed.has(msg.id);
      const into = this.container(parent);
      for (const b of msg.content ?? []) {
        if (b.type === "tool_use") {
          const c = this.cards.get(b.id);
          if (c) this.fillCard(c, b.input ?? {});
          else this.makeCard(b.id, b.name, b.input ?? {}, into);
        } else if (!streamed && b.type === "text" && b.text) {
          const el = h("div", "md", renderMarkdown(b.text));
          this.append(el, into);
        } else if (!streamed && b.type === "thinking" && b.thinking) {
          const el = document.createElement("details");
          el.className = "think";
          el.innerHTML = `<summary>Thought</summary><div class="tb"></div>`;
          el.querySelector(".tb")!.textContent = b.thinking;
          this.append(el, into);
        }
      }
    } else if (ev.type === "user") {
      const c = msg.content;
      if (typeof c === "string") { if (!ev.isSynthetic && !parent) this.addUser(c); return; }
      for (const b of c ?? []) {
        if (b.type === "tool_result") this.toolResult(b);
        else if (b.type === "text" && !parent && !String(b.text).startsWith("<")) this.addUser(b.text);
      }
    }
  }

  private toolResult(b: Json): void {
    const card = this.cards.get(b.tool_use_id);
    if (!card) return;
    const text = Array.isArray(b.content) ? b.content.map((x: Json) => x.text ?? "").join("\n") : String(b.content ?? "");
    card.result.innerHTML = `<div class="lbl">${b.is_error ? "Error" : "Result"}</div><pre>${esc(trunc(text, 20000))}</pre>`;
    card.stat.textContent = b.is_error ? "error" : "done";
    card.stat.className = "tstat " + (b.is_error ? "err" : "done");
  }

  history(messages: Json[]): void {
    this.clear();
    this.root.querySelector(".empty")?.remove();
    for (const m of messages) {
      if (m.type === "assistant" && !this.cur) this.beginTurn();
      if (m.type === "user" && typeof m.message?.content === "string") this.cur = null;
      this.message(m);
    }
    this.scroll(true);
  }

  notice(text: string, err = false): void {
    this.append(h("div", "notice" + (err ? " err" : ""), esc(text)), this.cur ?? undefined);
  }

  footer(r: Json): void {
    this.clearTyping();
    const into = this.cur ?? this.beginTurn();
    // Slash commands (e.g. /advisor, /context) answer with plain result text and no assistant message.
    if (!this.hasContent && !r.isError && r.result) {
      this.append(h("div", "md cmdout", renderMarkdown(String(r.result))), into);
    }
    this.append(h("div", "runfoot", esc(`${r.numTurns} turn${r.numTurns === 1 ? "" : "s"} · ${secs(r.durationMs)} (API ${secs(r.durationApiMs)}) · ${usd(r.totalCostUsd)} API-equivalent`)), into);
    for (const d of r.permissionDenials ?? []) {
      this.notice(`Permission denied for ${d.tool_name ?? "tool"} — switch the permission mode (acceptEdits / plan) or pre-approve it in Claude settings.`);
    }
    if (r.isError) this.notice(String(r.result || r.subtype), true);
    // streaming placeholders are final now
    for (const b of this.blocks.values()) if (b.kind === "text") b.el.classList.remove("cursor");
    for (const c of this.cards.values()) if (c.stat.textContent === "running…") { c.stat.textContent = ""; }
  }

}
