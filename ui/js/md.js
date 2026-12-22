// md.js — dependency-free markdown renderer for streaming chat text.
// Supports: headings, bold/italic/strikethrough, inline code, fenced code
// blocks with language tag, links, images, blockquotes, lists (nested by
// indent), tables, hr, and math-span passthrough ($...$ rendered as text).

import { highlight } from "./hl.js";

function esc(s) {
  return s
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

/* ---------- inline ---------- */
function inline(text) {
  let s = esc(text);
  // images ![alt](src)
  s = s.replace(/!\[([^\]]*)\]\(([^)\s]+)\)/g, (_m, alt, src) => {
    if (/^(https?:|data:image\/)/.test(src)) {
      return `<img src="${src}" alt="${alt}" loading="lazy">`;
    }
    return alt;
  });
  // links [text](url)
  s = s.replace(/\[([^\]]+)\]\(([^)\s]+)\)/g, (_m, txt, url) => {
    const safe = /^(https?:|mailto:|#|\/)/.test(url) ? url : "#";
    return `<a href="${safe}" target="_blank" rel="noopener noreferrer">${txt}</a>`;
  });
  // autolink bare urls
  s = s.replace(/(^|[\s(])((?:https?:\/\/)[^\s<)]+)/g, (_m, pre, url) => `${pre}<a href="${url}" target="_blank" rel="noopener noreferrer">${url}</a>`);
  // bold / italic / strikethrough / inline code
  s = s.replace(/`([^`]+)`/g, "<code>$1</code>");
  s = s.replace(/\*\*\*([^*]+)\*\*\*/g, "<strong><em>$1</em></strong>");
  s = s.replace(/\*\*([^*]+)\*\*/g, "<strong>$1</strong>");
  s = s.replace(/(^|[^*\w])\*([^*\n]+)\*(?!\w)/g, "$1<em>$2</em>");
  s = s.replace(/~~([^~]+)~~/g, "<del>$1</del>");
  return s;
}

/* ---------- fences ---------- */
function renderFence(code, lang) {
  const language = (lang || "").trim().toLowerCase();
  const body = highlight(code, language);
  const id = "cb" + Math.random().toString(36).slice(2, 9);
  return (
    `<div class="fence-wrap"><pre data-fence="${id}"><span class="code-lang">${esc(language || "text")}</span>` +
    `<span class="code-tools"><button data-copy="${id}" data-i18n-skip>Copy</button></span>` +
    `<code class="hl">${body}</code></pre></div>`
  );
}

/* ---------- block parse ---------- */
export function renderMarkdown(md) {
  if (!md) return "";
  const lines = md.replace(/\r\n/g, "\n").split("\n");
  const out = [];
  let i = 0;

  const flushParagraph = (buf) => {
    if (buf.length) out.push(`<p>${inline(buf.join("\n"))}</p>`);
    buf.length = 0;
  };

  const para = [];
  while (i < lines.length) {
    const line = lines[i];

    // fenced code
    const fence = line.match(/^```(\w*)\s*$/);
    if (fence) {
      flushParagraph(para);
      const lang = fence[1];
      const buf = [];
      i++;
      while (i < lines.length && !/^```\s*$/.test(lines[i])) {
        buf.push(lines[i]);
        i++;
      }
      i++; // skip closing fence (or EOF)
      out.push(renderFence(buf.join("\n"), lang));
      continue;
    }

    // heading
    const h = line.match(/^(#{1,4})\s+(.*)$/);
    if (h) {
      flushParagraph(para);
      const level = h[1].length;
      out.push(`<h${level}>${inline(h[2])}</h${level}>`);
      i++;
      continue;
    }

    // hr
    if (/^\s*(---+|\*\*\*+)\s*$/.test(line)) {
      flushParagraph(para);
      out.push("<hr>");
      i++;
      continue;
    }

    // blockquote
    if (/^\s*>\s?/.test(line)) {
      flushParagraph(para);
      const buf = [];
      while (i < lines.length && /^\s*>\s?/.test(lines[i])) {
        buf.push(lines[i].replace(/^\s*>\s?/, ""));
        i++;
      }
      out.push(`<blockquote>${renderMarkdown(buf.join("\n"))}</blockquote>`);
      continue;
    }

    // table
    if (/\|/.test(line) && i + 1 < lines.length && /^\s*\|?[\s:|-]+\|[\s:|-]*$/.test(lines[i + 1]) && /-/.test(lines[i + 1])) {
      flushParagraph(para);
      const parseRow = (l) =>
        l.trim().replace(/^\|/, "").replace(/\|$/, "").split("|").map((c) => c.trim());
      const header = parseRow(line);
      i += 2;
      const rows = [];
      while (i < lines.length && /\|/.test(lines[i]) && lines[i].trim() !== "") {
        rows.push(parseRow(lines[i]));
        i++;
      }
      let html = "<table><thead><tr>";
      for (const c of header) html += `<th>${inline(c)}</th>`;
      html += "</tr></thead><tbody>";
      for (const row of rows) {
        html += "<tr>";
        for (const c of row) html += `<td>${inline(c)}</td>`;
        html += "</tr>";
      }
      html += "</tbody></table>";
      out.push(html);
      continue;
    }

    // lists (with nesting by indent)
    const isLi = (l) => /^(\s*)([-*+]|\d+[.)])\s+/.test(l);
    if (isLi(line)) {
      flushParagraph(para);
      let listHtml = "";
      let depth = 0;
      const stack = [];
      const openList = (ordered, d) => {
        stack.push({ ordered, d });
        listHtml += ordered ? "<ol>" : "<ul>";
      };
      const closeList = () => {
        const top = stack.pop();
        listHtml += top.ordered ? "</ol>" : "</ul>";
      };
      while (i < lines.length && (isLi(lines[i]) || (stack.length && /^\s*\S/.test(lines[i]) && !isLi(lines[i]) && lines[i].trim() !== ""))) {
        const l = lines[i];
        const m = l.match(/^(\s*)([-*+]|\d+[.)])\s+(.*)$/);
        if (m) {
          const d = Math.min(4, Math.floor(m[1].replace(/\t/g, "  ").length / 2));
          const ordered = /\d/.test(m[2]);
          while (stack.length && stack[stack.length - 1].d > d) closeList();
          if (!stack.length || stack[stack.length - 1].d < d) {
            openList(ordered, d);
          } else if (stack[stack.length - 1].ordered !== ordered && stack[stack.length - 1].d === d) {
            closeList();
            openList(ordered, d);
          }
          listHtml += `<li>${inline(m[3])}`;
          // lazy continuation?
          if (i + 1 < lines.length && !isLi(lines[i + 1]) && /^\s{2,}\S/.test(lines[i + 1])) {
            // continuation text of this item
            i++;
            while (i < lines.length && !isLi(lines[i]) && /^\s{2,}\S/.test(lines[i])) {
              listHtml += inline(lines[i].trim());
              i++;
            }
            i--;
          }
          listHtml += "</li>";
        } else {
          // continuation (already consumed above in most cases)
          listHtml += inline(l.trim());
        }
        i++;
      }
      while (stack.length) closeList();
      out.push(listHtml);
      continue;
    }

    // checkbox list
    const cb = line.match(/^\s*[-*]\s+\[( |x|X)\]\s+(.*)$/);
    if (cb) {
      flushParagraph(para);
      const checked = cb[1].toLowerCase() === "x";
      out.push(`<div class="cb-line"><span class="cb-box">${checked ? "☒" : "☐"}</span> ${inline(cb[2])}</div>`);
      i++;
      continue;
    }

    // blank line
    if (line.trim() === "") {
      flushParagraph(para);
      i++;
      continue;
    }

    para.push(line);
    i++;
  }
  flushParagraph(para);
  return out.join("\n");
}

// strip markdown to plain text (for previews / titles)
export function mdToPlain(md, cap = 200) {
  const text = md
    .replace(/```[\s\S]*?```/g, " [code] ")
    .replace(/`([^`]+)`/g, "$1")
    .replace(/!\[([^\]]*)\]\([^)]*\)/g, "$1")
    .replace(/\[([^\]]+)\]\([^)]*\)/g, "$1")
    .replace(/^#{1,6}\s+/gm, "")
    .replace(/[*_~>|]+/g, "")
    .replace(/\s+/g, " ")
    .trim();
  return text.length > cap ? text.slice(0, cap) + "…" : text;
}
