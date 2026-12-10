// Small dependency-free Markdown renderer + syntax highlighter (theme colours via CSS vars).
export const esc = (s: string): string =>
  s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");

const KW = new Set(("as async await break case catch class const continue crate def default defer del do elif else enum except export extends " +
  "false finally fn for from func function go if impl import in interface is lambda let loop match mod module mut new nil none null of or and not " +
  "package pass priv private protected pub public raise ref return self static struct super switch this throw trait true try type typeof undefined " +
  "unsafe use var void where while with yield int string bool float char u8 u16 u32 u64 i32 i64 usize str echo fi then done esac select").split(/\s+/));
const HASH_LANGS = new Set(["python", "py", "sh", "bash", "shell", "zsh", "yaml", "yml", "toml", "ruby", "rb", "dockerfile", "make", "makefile", "conf", "ini"]);

export function highlight(code: string, lang: string): string {
  lang = lang.toLowerCase();
  if (lang === "diff" || lang === "patch") {
    return code.split("\n").map((l) => {
      const c = l.startsWith("+") && !l.startsWith("+++") ? "tok-add" : l.startsWith("-") && !l.startsWith("---") ? "tok-del" : l.startsWith("@@") ? "tok-k" : "";
      return c ? `<span class="${c}">${esc(l)}</span>` : esc(l);
    }).join("\n");
  }
  if (lang === "json") lang = "json";
  const hash = HASH_LANGS.has(lang);
  const com = hash ? "#[^\\n]*" : "\\/\\/[^\\n]*|\\/\\*[\\s\\S]*?(?:\\*\\/|$)";
  const str = lang === "rust" || lang === "rs"
    ? "\"(?:\\\\.|[^\"\\\\])*\"|'(?:\\\\.|[^'\\\\\\n])'"
    : "\"(?:\\\\.|[^\"\\\\\\n])*\"|'(?:\\\\.|[^'\\\\\\n])*'|`(?:\\\\.|[^`\\\\])*`";
  const re = new RegExp(`(${com})|(${str})|\\b(0x[0-9a-fA-F]+|\\d+(?:\\.\\d+)?)\\b|\\b([A-Za-z_][\\w]*)\\b(\\s*\\()?`, "g");
  let out = "", last = 0, m: RegExpExecArray | null;
  while ((m = re.exec(code))) {
    out += esc(code.slice(last, m.index));
    last = re.lastIndex;
    if (m[1] !== undefined) out += `<span class="tok-c">${esc(m[1])}</span>`;
    else if (m[2] !== undefined) out += `<span class="tok-s">${esc(m[2])}</span>`;
    else if (m[3] !== undefined) out += `<span class="tok-n">${esc(m[3])}</span>`;
    else {
      const w = m[4], paren = m[5] ?? "";
      if (KW.has(w)) out += `<span class="tok-k">${w}</span>${esc(paren)}`;
      else if (paren) out += `<span class="tok-f">${w}</span>${esc(paren)}`;
      else if (/^[A-Z][a-z0-9]/.test(w)) out += `<span class="tok-t">${w}</span>`;
      else out += w;
    }
  }
  return out + esc(code.slice(last));
}

function inline(src: string): string {
  const stash: string[] = [];
  let s = src.replace(/`([^`\n]+)`/g, (_, c) => { stash.push(`<code>${esc(c)}</code>`); return `\u0000${stash.length - 1}\u0000`; });
  s = esc(s);
  s = s.replace(/\[([^\]]+)\]\((https?:\/\/[^\s)]+)\)/g, '<a href="$2" data-ext="1">$1</a>');
  s = s.replace(/\*\*([^*\n]+)\*\*/g, "<strong>$1</strong>")
       .replace(/(^|[^*\w])\*([^*\n]+)\*(?!\w)/g, "$1<em>$2</em>")
       .replace(/~~([^~\n]+)~~/g, "<del>$1</del>");
  s = s.replace(/(^|[\s(])(https?:\/\/[^\s<)]+)/g, '$1<a href="$2" data-ext="1">$2</a>');
  return s.replace(/\u0000(\d+)\u0000/g, (_, i) => stash[+i]);
}

const isRow = (l: string) => l.includes("|") && l.trim().length > 1;
const isSep = (l: string) => /^\s*\|?\s*:?-{2,}:?\s*(\|\s*:?-{2,}:?\s*)*\|?\s*$/.test(l);
const cells = (l: string) => l.trim().replace(/^\|/, "").replace(/\|$/, "").split("|").map((c) => c.trim());
const LIST = /^(\s*)([-*+]|\d+[.)])\s+(.*)$/;

export function renderMarkdown(src: string): string {
  const lines = src.replace(/\r\n/g, "\n").split("\n");
  const out: string[] = [];
  let i = 0;
  const blockStart = (l: string) => /^```/.test(l) || /^#{1,6}\s/.test(l) || /^\s*>/.test(l) || LIST.test(l) || /^\s*(---+|\*\*\*+)\s*$/.test(l);
  while (i < lines.length) {
    const l = lines[i];
    let m: RegExpMatchArray | null;
    if ((m = l.match(/^```\s*([\w+-]*)/))) {
      const buf: string[] = [];
      i++;
      while (i < lines.length && !/^```\s*$/.test(lines[i])) buf.push(lines[i++]);
      i++;
      const lang = m[1] || "text";
      out.push(`<pre class="code"><div class="code-h"><span>${esc(lang)}</span><button class="small ghost" data-copy="1">Copy</button></div><code>${highlight(buf.join("\n"), lang)}</code></pre>`);
    } else if ((m = l.match(/^(#{1,6})\s+(.*)$/))) {
      out.push(`<h${m[1].length}>${inline(m[2])}</h${m[1].length}>`); i++;
    } else if (/^\s*(---+|\*\*\*+)\s*$/.test(l)) {
      out.push("<hr>"); i++;
    } else if (/^\s*>/.test(l)) {
      const buf: string[] = [];
      while (i < lines.length && /^\s*>/.test(lines[i])) buf.push(lines[i++].replace(/^\s*>\s?/, ""));
      out.push(`<blockquote>${renderMarkdown(buf.join("\n"))}</blockquote>`);
    } else if (isRow(l) && i + 1 < lines.length && isSep(lines[i + 1])) {
      const head = cells(l); i += 2;
      const rows: string[][] = [];
      while (i < lines.length && isRow(lines[i])) rows.push(cells(lines[i++]));
      out.push(`<table><thead><tr>${head.map((c) => `<th>${inline(c)}</th>`).join("")}</tr></thead><tbody>${rows.map((r) => `<tr>${r.map((c) => `<td>${inline(c)}</td>`).join("")}</tr>`).join("")}</tbody></table>`);
    } else if ((m = l.match(LIST))) {
      const stack: { tag: string; indent: number }[] = [];
      let html = "";
      while (i < lines.length && (m = lines[i].match(LIST))) {
        const indent = m[1].length, tag = /\d/.test(m[2]) ? "ol" : "ul";
        while (stack.length && indent < stack[stack.length - 1].indent) html += `</li></${stack.pop()!.tag}>`;
        if (!stack.length || indent > stack[stack.length - 1].indent) { html += `<${tag}>`; stack.push({ tag, indent }); }
        else html += "</li>";
        html += `<li>${inline(m[3])}`;
        i++;
      }
      while (stack.length) html += `</li></${stack.pop()!.tag}>`;
      out.push(html);
    } else if (l.trim() === "") {
      i++;
    } else {
      const buf = [l]; i++;
      while (i < lines.length && lines[i].trim() !== "" && !blockStart(lines[i])) buf.push(lines[i++]);
      out.push(`<p>${inline(buf.join("\n")).replace(/\n/g, "<br>")}</p>`);
    }
  }
  return out.join("");
}
