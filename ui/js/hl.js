// hl.js — tiny regex tokenizer for the fenced-code blocks.
// Covers the languages agents produce most: js/ts, python, rust, c/cpp,
// go, java, json, shell, html/xml, css, sql, toml/yaml. Unknown languages
// fall back to string/number/comment highlighting only.

const KEYWORDS = {
  js: "const let var function return if else for while class extends new this import export default try catch finally throw typeof instanceof async await yield switch case break continue do null undefined true false static get set of in delete void",
  ts: "const let var function return if else for while class extends implements interface type enum new this import export default try catch finally throw typeof instanceof async await yield switch case break continue do null undefined true false static get set of in delete void readonly public private protected as satisfies declare namespace abstract",
  python: "def class return if elif else for while import from as with try except finally raise lambda pass break continue global nonlocal assert yield async await None True False and or not in is del match case",
  rust: "fn let mut const static struct enum impl trait pub use mod crate self super match if else loop while for in return break continue as dyn ref move where unsafe extern type async await Box Vec String Some None Ok Err true false",
  c: "int char float double void long short unsigned signed struct union enum typedef static extern const volatile register return if else switch case default for while do break continue goto sizeof auto inline restrict NULL true false",
  cpp: "int char float double void bool long short unsigned signed struct union enum class template typename typedef static extern const constexpr volatile return if else switch case default for while do break continue goto sizeof new delete this namespace using public private protected virtual override final nullptr true false auto try catch throw operator explicit friend inline mutable noexcept",
  go: "package import func var const type struct interface map chan go defer return if else for range switch case default break continue fallthrough select nil true false string int int64 float64 bool byte rune error",
  java: "public private protected static final void int long double float boolean char byte short class interface enum extends implements new this super return if else for while switch case break continue try catch finally throw throws import package null true false abstract synchronized volatile transient instanceof",
  json: "true false null",
  shell: "if then else fi for do done while case esac function return in export local readonly echo cd ls rm mv cp mkdir sudo apt git curl wget grep sed awk cat chmod chown source alias unset set trap exec exit",
  sql: "select from where join left right inner outer on group by order having limit offset insert into values update set delete create table alter drop index view as and or not null is in like between distinct union all case when then end asc desc",
  toml: "true false",
  yaml: "true false null yes no on off",
};

const ALIAS = {
  javascript: "js", jsx: "js", mjs: "js", node: "js",
  typescript: "ts", tsx: "ts",
  py: "python", python3: "python",
  rs: "rust", golang: "go",
  cplusplus: "cpp", "c++": "cpp", cc: "cpp", hpp: "cpp",
  sh: "shell", bash: "shell", zsh: "shell", console: "shell", pwsh: "shell", powershell: "shell",
  yml: "yaml", html: "html", xml: "html", vue: "html", svelte: "html",
  css: "css", scss: "css", less: "css",
  mysql: "sql", postgres: "sql", sqlite: "sql", psql: "sql",
  rustc: "rust",
};

function esc(s) {
  return s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
}

export function highlight(code, langRaw) {
  const lang = ALIAS[(langRaw || "").toLowerCase()] || (langRaw || "").toLowerCase();
  const kw = KEYWORDS[lang] || "";
  const kwSet = new Set(kw ? kw.split(" ") : []);

  // token pattern: comments, strings, numbers, keywords, fn calls
  const isCStyle = !["python", "yaml", "toml"].includes(lang) || lang === "json";
  const hashComment = ["python", "shell", "yaml", "toml"].includes(lang);
  const parts = [];

  const push = (cls, text) => parts.push(cls ? `<span class="${cls}">${esc(text)}</span>` : esc(text));

  let i = 0;
  const n = code.length;
  let buf = "";
  const flush = () => {
    if (buf) {
      // split buffer into words to find keywords/numbers
      push("", buf);
      buf = "";
    }
  };

  while (i < n) {
    const ch = code[i];
    // line comments
    if ((code.startsWith("//", i) && isCStyle) || (ch === "#" && hashComment)) {
      flush();
      let j = i;
      while (j < n && code[j] !== "\n") j++;
      push("tok-com", code.slice(i, j));
      i = j;
      continue;
    }
    if (code.startsWith("/*", i)) {
      flush();
      let j = code.indexOf("*/", i + 2);
      j = j === -1 ? n : j + 2;
      push("tok-com", code.slice(i, j));
      i = j;
      continue;
    }
    // triple-quoted python strings
    if ((ch === '"' || ch === "'") && code.startsWith(ch.repeat(3), i)) {
      flush();
      const q = ch.repeat(3);
      let j = code.indexOf(q, i + 3);
      j = j === -1 ? n : j + 3;
      push("tok-str", code.slice(i, j));
      i = j;
      continue;
    }
    // strings
    if (ch === '"' || ch === "'" || ch === "`") {
      flush();
      let j = i + 1;
      while (j < n) {
        if (code[j] === "\\") { j += 2; continue; }
        if (code[j] === ch || code[j] === "\n") break;
        j++;
      }
      if (j < n && code[j] === ch) j++;
      push("tok-str", code.slice(i, j));
      i = j;
      continue;
    }
    // numbers
    if (/[0-9]/.test(ch) && (i === 0 || /[\s=:,\[({+\-*/<>!]/.test(code[i - 1] || ""))) {
      flush();
      let j = i;
      while (j < n && /[0-9a-fA-FxXoObB._]/.test(code[j])) j++;
      push("tok-num", code.slice(i, j));
      i = j;
      continue;
    }
    // words
    if (/[A-Za-z_$]/.test(ch)) {
      let j = i;
      while (j < n && /[A-Za-z0-9_$]/.test(code[j])) j++;
      const word = code.slice(i, j);
      flush();
      if (kwSet.has(word)) {
        push("tok-key", word);
      } else if (code[j] === "(") {
        push("tok-fn", word);
      } else if (/^[A-Z]/.test(word) && word.length > 1) {
        push("tok-type", word);
      } else {
        push("", word);
      }
      i = j;
      continue;
    }
    buf += ch;
    i++;
  }
  flush();
  return parts.join("");
}
