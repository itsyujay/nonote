let uid = 1;

const escapeHtml = (s) =>
  s
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");

export function inlineToHtml(text) {
  let s = escapeHtml(text);
  s = s.replace(/`([^`]+)`/g, "<code>$1</code>");
  s = s.replace(/\*\*([^*]+)\*\*/g, "<strong>$1</strong>");
  s = s.replace(/~~([^~]+)~~/g, "<s>$1</s>");
  s = s.replace(/\*([^*]+)\*/g, "<em>$1</em>");
  s = s.replace(/\[\[([^\]]+)\]\]/g, '<span class="wikilink" data-wiki="$1">$1</span>');
  s = s.replace(/\[([^\]]+)\]\(([^)]+)\)/g, '<a href="$2" rel="noopener">$1</a>');
  return s;
}

export function htmlToInline(html) {
  const doc = new DOMParser().parseFromString(`<div>${html}</div>`, "text/html");
  const root = doc.body.firstChild;
  function walk(node) {
    if (node.nodeType === Node.TEXT_NODE) return node.textContent || "";
    if (node.nodeType !== Node.ELEMENT_NODE) return "";
    const tag = node.tagName.toLowerCase();
    const inner = Array.from(node.childNodes).map(walk).join("");
    if (tag === "strong" || tag === "b") return `**${inner}**`;
    if (tag === "em" || tag === "i") return `*${inner}*`;
    if (tag === "s" || tag === "del") return `~~${inner}~~`;
    if (tag === "code") return `\`${inner}\``;
    if (tag === "a") return `[${inner}](${node.getAttribute("href") || ""})`;
    if (node.classList && node.classList.contains("wikilink")) return `[[${inner}]]`;
    if (tag === "br") return "\n";
    if (tag === "div" || tag === "p") return inner ? inner + "\n" : "";
    return inner;
  }
  return walk(root).replace(/\n$/, "");
}

export function parse(markdown) {
  const lines = markdown.replace(/\r\n?/g, "\n").split("\n");
  const blocks = [];
  let i = 0;
  const push = (b) => blocks.push({ id: `b${uid++}`, ...b });
  // YAML frontmatter: keep the raw block so saving cannot destroy it.
  if (lines[0] && lines[0].trim() === "---") {
    const close = lines.findIndex((line, idx) => idx > 0 && idx < 80 && line.trim() === "---");
    if (close > 0) {
      const body = lines.slice(1, close);
      const looksMeta =
        body.some((line) => /^[\w.-]+\s*:/.test(line)) &&
        body.every(
          (line) =>
            line.trim() === "" ||
            /^[\w.-]+\s*:/.test(line) ||
            /^\s/.test(line) ||
            /^\s*-/.test(line)
        );
      if (looksMeta) {
        push({ type: "frontmatter", text: lines.slice(0, close + 1).join("\n") });
        i = close + 1;
      }
    }
  }
  while (i < lines.length) {
    const line = lines[i];
    if (!line.trim()) {
      i++;
      continue;
    }
    if (/^```/.test(line)) {
      const lang = line.slice(3).trim();
      const body = [];
      i++;
      while (i < lines.length && !/^```/.test(lines[i])) body.push(lines[i++]);
      i++;
      push({ type: "code", lang, text: body.join("\n") });
      continue;
    }
    const image = /^!\[([^\]]*)\]\(([^)]+)\)\s*$/.exec(line);
    if (image) {
      push({ type: "image", alt: image[1], src: image[2] });
      i++;
      continue;
    }
    if (line.trim().startsWith("|")) {
      const rawRows = [];
      while (i < lines.length && lines[i].trim().startsWith("|")) rawRows.push(lines[i++]);
      if (rawRows.length >= 2) {
        const splitCells = (row) =>
          row
            .trim()
            .replace(/^\|/, "")
            .replace(/\|$/, "")
            .replace(/\\\|/g, "\u0000")
            .split("|")
            .map((c) => c.trim().replace(/\u0000/g, "|"));
        push({
          type: "table",
          header: splitCells(rawRows[0]),
          align: splitCells(rawRows[1]),
          rows: rawRows.slice(2).map(splitCells),
        });
        continue;
      }
      i -= rawRows.length;
    }
    const heading = /^(#{1,6})\s+(.*)$/.exec(line);
    if (heading) {
      push({ type: "heading", level: heading[1].length, text: heading[2] });
      i++;
      continue;
    }
    if (/^\s*([-*_])\1{2,}\s*$/.test(line)) {
      push({ type: "hr", text: "" });
      i++;
      continue;
    }
    const task = /^(\s*)[-*+]\s+\[([ xX])\]\s+(.*)$/.exec(line);
    if (task) {
      push({
        type: "task",
        depth: Math.floor(task[1].length / 2),
        checked: task[2].toLowerCase() === "x",
        text: task[3],
      });
      i++;
      continue;
    }
    const bullet = /^(\s*)[-*+]\s+(.*)$/.exec(line);
    if (bullet) {
      push({ type: "bullet", depth: Math.floor(bullet[1].length / 2), text: bullet[2] });
      i++;
      continue;
    }
    const ordered = /^(\s*)\d+\.\s+(.*)$/.exec(line);
    if (ordered) {
      push({ type: "ordered", depth: Math.floor(ordered[1].length / 2), text: ordered[2] });
      i++;
      continue;
    }
    const quote = /^>\s?(.*)$/.exec(line);
    if (quote) {
      push({ type: "quote", text: quote[1] });
      i++;
      continue;
    }
    push({ type: "paragraph", text: line });
    i++;
  }
  if (!blocks.length) push({ type: "paragraph", text: "" });
  return blocks;
}

export function serialize(blocks) {
  const out = [];
  let prevList = false;
  for (const b of blocks) {
    const indent = "  ".repeat(b.depth || 0);
    const isList = b.type === "bullet" || b.type === "ordered" || b.type === "task";
    let line = "";
    switch (b.type) {
      case "heading":
        line = `${"#".repeat(b.level || 1)} ${b.text}`;
        break;
      case "bullet":
        line = `${indent}- ${b.text}`;
        break;
      case "ordered":
        line = `${indent}1. ${b.text}`;
        break;
      case "task":
        line = `${indent}- [${b.checked ? "x" : " "}] ${b.text}`;
        break;
      case "quote":
        line = `> ${b.text}`;
        break;
      case "code":
        line = "```" + (b.lang || "") + "\n" + b.text + "\n```";
        break;
      case "hr":
        line = "---";
        break;
      case "image":
        line = `![${b.alt || ""}](${b.src || ""})`;
        break;
      case "frontmatter":
        line = b.text;
        break;
      case "table": {
        const row = (cells) => `| ${cells.join(" | ")} |`;
        const align = (b.align && b.align.length ? b.align : b.header.map(() => "---"));
        line = [row(b.header), row(align), ...b.rows.map(row)].join("\n");
        break;
      }
      default:
        line = b.text;
    }
    if (isList && prevList) {
      out.push(line);
    } else {
      if (out.length) out.push("");
      out.push(line);
    }
    prevList = isList;
  }
  return out.join("\n") + "\n";
}
