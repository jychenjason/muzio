// muzio frontend: hierarchy, source view with Annotations, waveform, and the links between them.
"use strict";
const invoke = (cmd, args) => window.__TAURI__.core.invoke(cmd, args);
const $ = (id) => document.getElementById(id);
const ROW_H = 22;

const st = {
  info: null,
  radix: "hex",
  sync: { cursor: true, selection: true, scope: true },
  scope: null, // selected scope id
  source: null, // {instance, file, line, text, module, scope_path}
  names: new Map(), // identifier -> signal id, for the source shown
  insts: new Map(), // identifier -> [child Instance nodes], for the source shown
  modules: new Set(), // names of the Modules (interfaces, programs) the design instantiates
  ann: new Map(), // identifier -> value text at the Cursor
  selected: null, // selected signal id
  cursor: 0,
  markers: [],
  /// Aliases the user set (signal id → [[value, name]]), saved with the session.
  aliases: new Map(),
  view: { t0: 0, t1: 1 },
  tracks: [], // {row, track, expanded, fields, group}; a group's rows are next to each other
  selectedRows: new Set(), // track indices
};

// ---------- status / errors ----------
/// The status line; also logged in Messages (level info) unless `log` is false.
function status(msg, log = true) {
  $("status-msg").textContent = msg;
  if (log) logMsg(msg);
}
async function call(cmd, args) {
  try { return await invoke(cmd, args); }
  catch (e) { $("status-msg").textContent = `${cmd}: ${e}`; logMsg(`${cmd}: ${e}`, { level: "error" }); throw e; }
}

// ---------- Messages: the log shown in the bottom pane's first tab ----------
// An entry has a level (info: status messages; result: answers to a request, e.g. what a search
// found; warn; error) and may list items to click (each goes somewhere).
const MSG_MAX = 1000;
let unread = 0;
function showUnread(n) {
  unread = n;
  $("msg-unread").textContent = n || "";
  $("pane-show").textContent = `▴ Messages / Waveform${n ? ` (${n})` : ""}`;
}
/// Shows the bottom pane's tab `name`: "wave" or "messages".
function showTab(name) {
  const msgs = name === "messages";
  $("wave-pane").classList.toggle("messages", msgs);
  for (const b of document.querySelectorAll("#bottom-tabs .tab")) b.classList.toggle("active", b.dataset.tab === name);
  if (msgs && !sourceOnly()) showUnread(0);
  if (!msgs) viewChanged(); // the canvas had no size while hidden
}
const messagesShown = () => !sourceOnly() && $("wave-pane").classList.contains("messages");
for (const b of document.querySelectorAll("#bottom-tabs .tab")) b.onclick = () => showTab(b.dataset.tab);

// Source only: the bottom pane (Messages and Waveform) hidden for now, the source in its room.
// What would bring a tab up meanwhile only picks it: the status line's button counts what came.
const sourceOnly = () => document.body.classList.contains("source-only");
function setSourceOnly(on) {
  document.body.classList.toggle("source-only", on);
  $("pane-show").hidden = !on;
  if (on) return;
  showTab($("wave-pane").classList.contains("messages") ? "messages" : "wave");
  renderWaveRows(); // the list had no height while hidden
}
$("pane-show").onclick = $("pane-hide").onclick = () => setSourceOnly(!sourceOnly());
document.addEventListener("keydown", (e) => {
  if (e.ctrlKey && !e.shiftKey && !e.altKey && e.key.toLowerCase() === "j" && !document.querySelector("dialog[open]")) { e.preventDefault(); setSourceOnly(!sourceOnly()); }
});

/// Adds an entry: `items` are [{kind, label, detail, act, dbl}] to click; `show` brings the tab up.
function logMsg(text, { level = "info", items = null, show = false } = {}) {
  const list = $("msg-list");
  if (!list) return null;
  if (level === "info" && !$("msg-info").checked) return null;
  const last = list.lastElementChild;
  // The same message again: counted on the last entry.
  if (!items && last && last.dataset.text === text && last.dataset.level === level) {
    const n = Number(last.dataset.times || 1) + 1;
    last.dataset.times = n;
    last.querySelector(".times").textContent = `×${n}`;
    return last;
  }
  const el = document.createElement("div");
  el.className = `msg ${level}`;
  el.dataset.text = text;
  el.dataset.level = level;
  const time = new Date().toTimeString().slice(0, 8);
  el.innerHTML = `<span class="time">${time}</span><span class="text">${esc(text)}</span><span class="times"></span>`;
  if (items?.length) {
    const box = document.createElement("div");
    box.className = "msg-items";
    for (const it of items) {
      const h = document.createElement("div");
      h.className = "hit";
      h.innerHTML = `<span class="k">${esc(it.kind ?? "")}</span><span class="tx">${esc(it.label)}</span><span class="pth">${esc(it.detail ?? "")}</span>`;
      if (it.title) h.title = it.title;
      h.onclick = () => {
        list.querySelectorAll(".hit.active").forEach((x) => x.classList.remove("active"));
        h.classList.add("active");
        it.act?.();
      };
      if (it.dbl) h.ondblclick = it.dbl;
      box.appendChild(h);
    }
    el.appendChild(box);
  }
  const atEnd = list.scrollTop + list.clientHeight >= list.scrollHeight - 4;
  list.appendChild(el);
  while (list.children.length > MSG_MAX) list.firstElementChild.remove();
  if (atEnd || show) el.scrollIntoView({ block: "nearest" });
  if (show) showTab("messages");
  if (level !== "info" && !messagesShown()) showUnread(unread + 1);
  return el;
}
function clearMessages() { $("msg-list").innerHTML = ""; showUnread(0); }
/// The messages as text: a line each, its found items indented below it.
function messagesText() {
  const lines = [];
  for (const m of $("msg-list").querySelectorAll(".msg")) {
    const t = (sel) => m.querySelector(sel)?.textContent ?? "";
    const level = m.dataset.level === "info" ? "" : `[${m.dataset.level}] `;
    lines.push(`${t(":scope > .time")} ${level}${t(":scope > .text")}${t(":scope > .times") ? " " + t(":scope > .times") : ""}`);
    for (const h of m.querySelectorAll(".msg-items .hit"))
      lines.push("    " + [".k", ".tx", ".pth"].map((c) => h.querySelector(c)?.textContent ?? "").filter(Boolean).join("  "));
  }
  return lines.length ? lines.join("\n") + "\n" : "";
}
/// Writes the messages to `path`, asked for when not given.
async function saveMessages(path = null) {
  const text = messagesText();
  if (!text) { status("No messages to save"); return; }
  const cwd = st.lastReq?.cwd ?? "";
  path ??= await pickPath("save", "Save messages as", cwd ? `${cwd.replace(/\/$/, "")}/` : null,
    [{ name: "Logs (*.log, *.txt)", extensions: ["log", "txt"] }, { name: "All files", extensions: ["*"] }], "muzio_messages.log");
  if (!path) return;
  if (!/\.[^/]*$/.test(basename(path))) path += ".log";
  try { await call("text_write", { path, text }); } catch { return; } // the error is in Messages
  status(`${$("msg-list").children.length} message(s) saved to ${path}`);
}
$("msg-view").addEventListener("contextmenu", (e) => {
  const sel = String(getSelection() ?? "");
  const items = [];
  if (sel && $("msg-list").contains(getSelection().anchorNode)) items.push(["Copy", "", () => copyText(sel, "selection")]);
  items.push(["Save messages…", "", () => saveMessages()], ["Clear messages", "", clearMessages]);
  showMenu(e, items);
});

// ---------- open ----------
async function openDesign(req) {
  status("Indexing / loading…");
  st.info = await call("open_design", { req });
  afterOpen(req);
}
/// Whether the design is stale, and its errors.
function showDesignState() {
  const i = st.info;
  $("stale").hidden = i.stale_files.length === 0;
  $("stale-msg").textContent = `Design Database is stale: ${i.stale_files.length} source file(s) changed.`;
  $("diag-link").textContent = i.errors + i.warnings ? `${i.errors} error(s), ${i.warnings} warning(s)` : "";
}
/// What is open, to Messages: the design (filelist, Top), the Waveform File, the directory.
function showRequest(req) {
  const what = [req.filelist && `-f ${req.filelist}`, req.top && `-top ${req.top}`, req.wave ? absolute(req.wave, req.cwd) : "(no waveform: File ▸ Load wave…)"].filter(Boolean).join("  ");
  logMsg(`${what}  (in ${req.cwd})`);
}
function afterOpen(req) {
  const i = st.info;
  showRequest(req);
  // A new Waveform File: the next poll takes its state as the one loaded.
  loadedStamp = seenStamp = null;
  if (req.cwd !== cfg.dir) loadSettings(req.cwd);
  showDesignState();
  navClear();
  st.view = { t0: 0, t1: Math.max(1, i.end_time) };
  st.cursor = Math.min(st.cursor, i.end_time);
  invoke("module_names").then((m) => { st.modules = new Set(m); if (st.source) renderSource(true); }).catch(() => {});
  renderTree();
  status(`Loaded. End time ${fmtTime(i.end_time)}` + (i.auto_rules.length ? `; binding root offset ${i.auto_rules.map(r => r.wave_scope + "→" + r.design_scope).join(", ")}` : ""));
}

function fmtTime(t) {
  const fs = t * (st.info ? st.info.timescale_fs : 1000);
  const units = [[1e15, "s"], [1e12, "ms"], [1e9, "us"], [1e6, "ns"], [1e3, "ps"], [1, "fs"]];
  for (const [d, u] of units) if (fs >= d || d === 1) return `${+(fs / d).toFixed(3)}${u}`;
}

// ---------- hierarchy ----------
const treeNodes = new Map(); // scope id -> {el, childrenEl, loaded, node}

/// `select`: also selects the first Top.
async function renderTree(select = true) {
  const tree = $("tree");
  tree.innerHTML = "";
  treeNodes.clear();
  const kids = await call("children", { scope: st.info.root });
  for (const s of kids.scopes) tree.appendChild(treeNode(s, 0));
  if (select && kids.scopes.length) {
    await toggle(kids.scopes[0].id, true);
    await selectScope(kids.scopes[0].id);
  }
}

function treeNode(s, depth) {
  const wrap = document.createElement("div");
  const el = document.createElement("div");
  el.className = "node";
  el.style.paddingLeft = `${4 + depth * 14}px`;
  const label = s.kind === "generate" ? s.name : `${s.name}`;
  const def = s.def_name && s.kind !== "interface_port" ? `(${s.def_name})` : s.kind === "interface_port" ? "(port)" : "";
  el.innerHTML = `<span class="twist">${hasScopeKids(s) ? "▸" : ""}</span>${esc(label)}<span class="kind ${s.kind}">${esc(def)}</span>`;
  el.title = s.path;
  const childrenEl = document.createElement("div");
  childrenEl.hidden = true;
  wrap.append(el, childrenEl);
  treeNodes.set(s.id, { el, childrenEl, loaded: false, node: s, depth });
  el.querySelector(".twist").onclick = (e) => { e.stopPropagation(); toggle(s.id); };
  // An Instance clicked in the hierarchy: where it is instantiated (a double-click on its name
  // there goes on to its Module).
  el.onclick = () => selectScope(s.id, { atInstantiation: true });
  el.ondblclick = () => toggle(s.id);
  // Dropped on the waveform: the Instance's signals.
  el.onmousedown = (e) => { if (!e.target.classList.contains("twist")) startDrag(e, { kind: "signal", scope: s.id, label: `${s.path} (signals)` }); };
  return wrap;
}
function hasScopeKids(s) { return s.has_children && s.kind !== "interface_port"; }

async function toggle(id, open) {
  const t = treeNodes.get(id);
  if (!t) return;
  if (!t.loaded) {
    const kids = await call("children", { scope: id });
    for (const c of kids.scopes) t.childrenEl.appendChild(treeNode(c, t.depth + 1));
    t.loaded = true;
    if (!kids.scopes.length) t.el.querySelector(".twist").textContent = "";
  }
  t.childrenEl.hidden = open === undefined ? !t.childrenEl.hidden : !open;
  if (t.el.querySelector(".twist").textContent) t.el.querySelector(".twist").textContent = t.childrenEl.hidden ? "▸" : "▾";
}

/// Expands the tree down to `path` and returns its scope id.
async function revealScope(path) {
  let level = [...treeNodes.values()].filter((t) => t.depth === 0);
  for (;;) {
    const hit = level.find((t) => path === t.node.path || path.startsWith(t.node.path + ".") || path.startsWith(t.node.path + "["));
    if (!hit) return null;
    if (hit.node.path === path) { hit.el.scrollIntoView({ block: "nearest" }); return hit.node.id; }
    await toggle(hit.node.id, true);
    level = [...treeNodes.values()].filter((t) => t.depth === hit.depth + 1 && t.el.parentElement.parentElement === hit.childrenEl);
  }
}

/// Selects a scope in the hierarchy and lists its Signals.
async function markScope(id) {
  for (const t of treeNodes.values()) t.el.classList.toggle("selected", t.node.id === id);
  st.scope = id;
  const kids = await call("children", { scope: id });
  renderSignals(kids.signals, treeNodes.get(id)?.node);
}
/// `atInstantiation`: an Instance's source where it is instantiated, not its Module's.
async function selectScope(id, { atInstantiation = false } = {}) {
  await markScope(id);
  if (st.sync.scope) await showSource(id, undefined, atInstantiation);
}

let shownSignals = { signals: [], node: null };
const SIG_KINDS = ["input", "output", "inout", "internal", "parameter"];
/// The kind a Signal is listed under (Signals pane's kinds menu).
function sigKind(g) {
  if (g.kind === "parameter") return "parameter";
  if (g.direction === "in") return "input";
  if (g.direction === "out") return "output";
  if (g.direction === "inout" || g.direction === "ref") return "inout";
  return "internal";
}
/// The name filter as a test: plain text matches anywhere; `*` and `?` match the whole name.
function nameTest(text) {
  const f = text.trim().toLowerCase();
  if (!f) return () => true;
  if (!/[*?]/.test(f)) return (n) => n.toLowerCase().includes(f);
  const re = new RegExp("^" + f.replace(/[.+^${}()|[\]\\]/g, "\\$&").replace(/\*/g, ".*").replace(/\?/g, ".") + "$");
  return (n) => re.test(n.toLowerCase());
}
function renderSignals(signals, node) {
  shownSignals = { signals, node };
  const all = signals.length;
  const test = nameTest($("sig-filter").value);
  signals = signals.filter((g) => cfg.kinds.has(sigKind(g)) && test(g.name));
  $("signals-count").textContent = signals.length < all ? `${signals.length}/${all}` : "";
  $("signals-scope").textContent = node ? node.path : "";
  const box = $("signals");
  box.innerHTML = "";
  if (node && node.kind === "interface_port") {
    box.innerHTML = `<div class="sigrow" style="color:var(--dim)">connected to ${esc(node.target_path || "interface instance")}</div>`;
  }
  for (const g of signals) {
    const el = document.createElement("div");
    el.className = "sigrow" + (g.bound || g.elements.length || g.lazy_range ? "" : " unbound") + (g.id === st.selected ? " selected" : "");
    el.dataset.signal = g.id;
    el.innerHTML = `<span class="dir">${esc(g.direction || (g.kind === "parameter" ? "param" : ""))}</span><span class="nm">${esc(g.name)}</span><span class="ty">${esc(g.ty)}</span>`;
    el.title = g.bound ? g.path : `${g.path} (Unbound: not in the Waveform File)`;
    el.onmousedown = (e) => startDrag(e, { kind: "signal", signal: g.id, label: g.path });
    el.onclick = () => selectSignal(g.id, "rtl");
    el.ondblclick = () => addSignal(g.id);
    box.appendChild(el);
  }
}

// ---------- source view ----------
const KEYWORDS = new Set("module endmodule interface endinterface package endpackage import input output inout logic wire reg bit int integer always always_ff always_comb always_latch assign begin end if else case endcase for genvar generate endgenerate parameter localparam typedef enum struct packed modport initial posedge negedge or and not function endfunction task endtask return default unique priority".split(" "));

// Back and forward through the places the source showed. A place is kept by path (ids change when
// the design is indexed again): the scope, how it is shown, the file, the line, the scrolling.
const nav = { list: [], at: -1, off: 0 };
const NAV_MAX = 200;
const hlLineNo = () => Number($("source").querySelector(".ln.hl")?.dataset.line ?? 0) || null;
const placeNow = () => ({ path: st.source.instance == null ? null : st.source.scope_path, atInstantiation: !!st.source.at_instantiation,
  file: st.source.file, included: !!st.source.included, line: hlLineNo(), top: $("source").scrollTop });
/// Before the source changes: where the place being left is scrolled to.
function navLeave() { if (!nav.off && nav.at >= 0) nav.list[nav.at].top = $("source").scrollTop; }
/// After it changed: the place shown now, unless it is the one already there.
function navPush() {
  if (nav.off || !st.source?.file) return;
  const p = placeNow(), cur = nav.list[nav.at];
  if (cur && ["path", "atInstantiation", "file", "line"].every((k) => cur[k] === p[k])) return;
  nav.list.length = nav.at + 1;
  nav.list.push(p);
  if (nav.list.length > NAV_MAX) nav.list.shift();
  nav.at = nav.list.length - 1;
  navButtons();
}
function navButtons() { $("nav-back").disabled = nav.at <= 0; $("nav-fwd").disabled = nav.at >= nav.list.length - 1; }
function navClear() { nav.list = []; nav.at = -1; navButtons(); }
/// Shows a place; false if it is no longer in the design.
async function showPlace(p) {
  if (p.path == null) await showFile(p.file, p.line);
  else {
    const id = await revealScope(p.path);
    if (id == null) return false;
    await markScope(id);
    await showSource(id, p.line, p.atInstantiation);
    if (p.included) await showInclude(p.file, p.line);
  }
  $("source").scrollTop = p.top;
  return true;
}
let navBusy = false;
async function navGo(d) {
  const to = nav.at + d;
  if (navBusy || to < 0 || to >= nav.list.length) return;
  navLeave();
  navBusy = true;
  nav.off++;
  try {
    nav.at = to;
    const p = nav.list[to];
    status(await showPlace(p) ? `${p.path ?? basename(p.file)}${p.line ? `, line ${p.line}` : ""}` : `${p.path} is not in the design now`, false);
  } finally { nav.off--; navBusy = false; navButtons(); }
}
$("nav-back").onclick = () => navGo(-1);
$("nav-fwd").onclick = () => navGo(1);
document.addEventListener("keydown", (e) => {
  if (!e.altKey || e.ctrlKey || e.shiftKey || !["ArrowLeft", "ArrowRight"].includes(e.key)) return;
  e.preventDefault();
  navGo(e.key === "ArrowLeft" ? -1 : 1);
});
// A mouse's back and forward buttons.
document.addEventListener("mousedown", (e) => { if (e.button === 3 || e.button === 4) { e.preventDefault(); navGo(e.button === 3 ? -1 : 1); } });

async function showSource(scopeId, line, atInstantiation = false) {
  navLeave();
  const src = await call("scope_source", { scope: scopeId, atInstantiation });
  const changed = !st.source || st.source.file !== src.file || st.source.instance !== src.instance;
  st.source = src;
  $("source-title").textContent = !src.file ? src.scope_path || "Source"
    : src.at_instantiation ? `${src.scope_path}  —  instantiated in ${src.module ?? ""}  (${src.file}:${src.line})`
    : `${src.scope_path}  —  ${src.module ?? ""}  (${src.file})`;
  // Names of the Signals visible in this Instance's source (own + generate blocks).
  if (changed) {
    st.names = new Map();
    st.insts = new Map();
    st.macroUses = new Map();
    await collectNames(src.instance);
  }
  await refreshAnnotations(false);
  await readMarks();
  renderSource();
  scrollToLine(line ?? src.line);
  navPush();
}

async function collectNames(scopeId) {
  const kids = await call("children", { scope: scopeId });
  for (const g of kids.signals) if (!st.names.has(g.name)) st.names.set(g.name, g.id);
  for (const s of kids.scopes) {
    if (s.kind === "generate") await collectNames(s.id);
    // Instances made here (in a generate loop, one per iteration).
    else if (["module", "interface", "program"].includes(s.kind)) {
      if (!st.insts.has(s.name)) st.insts.set(s.name, []);
      st.insts.get(s.name).push(s);
      // Made by a macro: its line can show the expansion.
      if (s.macro_use) {
        const m = s.macro_use;
        if (!st.macroUses.has(m.line)) st.macroUses.set(m.line, []);
        // One statement may make several Instances: its text once.
        if (!st.macroUses.get(m.line).some((u) => u.text === m.text)) st.macroUses.get(m.line).push({ ...m, path: s.path });
      }
    }
  }
}

async function refreshAnnotations(render = true) {
  st.ann = new Map();
  if (!cfg.annotate) { if (render && st.source) renderSource(true); return; }
  if (!st.source || st.source.instance == null || !st.info || !st.info.wave) return;
  const list = await call("annotations", { scope: st.source.instance, time: Math.round(st.cursor), radix: st.radix });
  for (const a of list) st.ann.set(a.name, a.text);
  if (render) renderSource(true);
}

// Lines whose macro expansion is shown, by file and line: they stay open while the file is.
st.macroOpen = new Set();
const macroKey = (line) => `${st.source?.file}:${line}`;
/// The expansion of a macro use, as lines under it: highlighted, with values, its names links.
function expansionBlock(u) {
  const box = document.createElement("div");
  box.className = "mexp-box";
  box.dataset.macro = u.macro;
  const head = document.createElement("div");
  head.className = "mexp head";
  head.innerHTML = `<span class="no"></span><span>\`${esc(u.macro)} expands to:</span>`;
  box.appendChild(head);
  let inBlock = false;
  for (const line of u.text.split("\n")) {
    const r = highlight(line, inBlock);
    inBlock = r.inBlock;
    const el = document.createElement("div");
    el.className = "mexp";
    el.innerHTML = `<span class="no"></span><span>${r.html}</span>`;
    box.appendChild(el);
  }
  return box;
}
function toggleMacro(line) {
  const k = macroKey(line);
  st.macroOpen.has(k) ? st.macroOpen.delete(k) : st.macroOpen.add(k);
  renderSource(true);
}

// What the preprocessor did to the file shown: the files its `includes name, and the text that
// `ifdef and the like left out.
async function readMarks() {
  st.marks = st.source?.file ? await invoke("source_marks", { file: st.source.file }).catch(() => null) : null;
}
/// A source line as HTML: inactive text dimmed and without links, an `include's file name a link.
/// `cuts`: its parts of either kind, [{from, to, target?}] in columns from 0, in order.
function lineHtml(line, inBlock, cuts) {
  if (!cuts) return highlight(line, inBlock);
  let html = "", at = 0;
  const plain = (to) => { const r = highlight(line.slice(at, to), inBlock); html += r.html; inBlock = r.inBlock; at = to; };
  for (const c of cuts) {
    if (c.from < at) continue; // within the one before it
    plain(c.from);
    const text = esc(line.slice(c.from, c.to));
    html += c.target ? `<span class="inc" data-include="${esc(c.target)}" title="Go to ${esc(c.target)}">${text}</span>` : `<span class="off">${text}</span>`;
    at = Math.min(c.to, line.length);
  }
  plain(line.length);
  return { html, inBlock };
}
/// The parts of each line that `st.marks` names, by line number.
function lineCuts(lines) {
  const cuts = new Map();
  const add = (n, c) => { if (!cuts.has(n)) cuts.set(n, []); cuts.get(n).push(c); };
  for (const [l0, c0, l1, c1] of st.marks?.inactive ?? [])
    for (let n = l0; n <= Math.min(l1, lines.length); n++) {
      const from = n === l0 ? c0 - 1 : 0, to = n === l1 ? c1 - 1 : lines[n - 1].length;
      if (from < to) add(n, { from, to });
    }
  for (const i of st.marks?.includes ?? []) add(i.line, { from: i.col - 1, to: i.col - 1 + i.len, target: i.target });
  for (const list of cuts.values()) list.sort((a, b) => a.from - b.from);
  return cuts;
}

function renderSource(keepScroll) {
  const box = $("source");
  const top = box.scrollTop;
  box.innerHTML = "";
  const text = st.source?.text;
  if (text == null) { box.textContent = st.source?.file ? "(cannot read file)" : "(no source)"; return; }
  const frag = document.createDocumentFragment();
  let inBlock = false;
  const lines = text.split("\n"), cuts = lineCuts(lines);
  lines.forEach((line, i) => {
    const el = document.createElement("div");
    el.className = "ln";
    el.dataset.line = i + 1;
    const r = lineHtml(line, inBlock, cuts.get(i + 1));
    inBlock = r.inBlock;
    // A macro that makes Instances: ＋ shows what it expands to, under the line.
    const uses = st.macroUses?.get(i + 1);
    const open = uses && st.macroOpen.has(macroKey(i + 1));
    const mx = uses ? `<span class="mx" data-mline="${i + 1}" title="${open ? "Hide" : "Show"} the expansion of \`${esc(uses[0].macro)}">${open ? "−" : "+"}</span>` : "";
    el.innerHTML = `<span class="no">${mx}${i + 1}</span><span>${r.html}</span>`;
    frag.appendChild(el);
    if (open) for (const u of uses) frag.appendChild(expansionBlock(u));
  });
  box.appendChild(frag);
  if (keepScroll) box.scrollTop = top;
  markSelectedInSource();
  if (findMode === "find") findUpdate(!keepScroll);
  else if (findMode === "line") $("goto-range").textContent = `1–${$("source").querySelectorAll(".ln").length}`;
}

function highlight(line, inBlock) {
  let html = "";
  let i = 0;
  while (i < line.length) {
    if (inBlock) {
      const end = line.indexOf("*/", i);
      const stop = end < 0 ? line.length : end + 2;
      html += `<span class="cm">${esc(line.slice(i, stop))}</span>`;
      i = stop;
      inBlock = end < 0;
      continue;
    }
    const rest = line.slice(i);
    if (rest.startsWith("//")) { html += `<span class="cm">${esc(rest)}</span>`; break; }
    if (rest.startsWith("/*")) { inBlock = true; continue; }
    const id = /^[A-Za-z_][A-Za-z0-9_$]*/.exec(rest);
    if (id) {
      const w = id[0];
      if (KEYWORDS.has(w)) html += `<span class="kw">${w}</span>`;
      // `.name` is a port of the instantiated module or a member, not this scope's Signal.
      else if (st.names.has(w) && !/\.\s*$/.test(line.slice(0, i))) {
        const sid = st.names.get(w);
        html += `<span class="sig" data-signal="${sid}">${w}</span>`;
        // Unpacked arrays: show each bound element's value.
        if (st.ann.has(w)) html += `<span class="ann">${esc(st.ann.get(w))}</span>`;
        else {
          const els = [...st.ann.keys()].filter((k) => k.startsWith(w + "["));
          if (els.length) html += `<span class="ann">{${els.map((k) => esc(st.ann.get(k))).join(",")}}</span>`;
        }
      } else if (!/\.\s*$/.test(line.slice(0, i)) && st.insts.has(w)) html += `<span class="inst" data-inst="${w}" title="Double-click: its Module's definition">${w}</span>`;
      else if (!/\.\s*$/.test(line.slice(0, i)) && st.modules.has(w)) html += `<span class="mod" data-module="${w}" title="Double-click: where it is instantiated">${w}</span>`;
      else html += w;
      i += w.length;
      continue;
    }
    const num = /^(\d+'[sS]?[bBoOdDhH][0-9a-fA-FxXzZ_]+|'[01xXzZ]|\d+)/.exec(rest);
    if (num) { html += `<span class="num">${esc(num[0])}</span>`; i += num[0].length; continue; }
    html += esc(line[i]);
    i++;
  }
  return { html, inBlock };
}

function scrollToLine(line) {
  if (!line) return;
  const el = $("source").querySelector(`.ln[data-line="${line}"]`);
  if (!el) return;
  $("source").querySelectorAll(".ln.hl").forEach((e) => e.classList.remove("hl"));
  el.classList.add("hl");
  el.scrollIntoView({ block: "center" });
}

function markSelectedInSource() {
  $("source").querySelectorAll(".sig").forEach((e) => e.classList.toggle("selected", Number(e.dataset.signal) === st.selected));
}

$("source").addEventListener("mousedown", (e) => {
  const sid = e.target.dataset?.signal;
  if (sid) { e.preventDefault(); startDrag(e, { kind: "signal", signal: Number(sid), label: e.target.textContent }); }
});
$("source").addEventListener("click", (e) => {
  const d = e.target.dataset ?? {};
  if (d.mline) return toggleMacro(Number(d.mline));
  if (d.include) return showInclude(d.include);
  if (d.signal) selectSignal(Number(d.signal), "rtl");
});

// ---------- Modules and Instances named in the source ----------
/// Shows a scope's source at `line`, with the scope selected in the hierarchy and its Signals.
async function showScopeAt(scopeId, path, line) {
  const id = (path ? await revealScope(path) : null) ?? scopeId;
  await markScope(id);
  await showSource(scopeId, line);
}
/// The source line where Instance `h` (from instances_of) is instantiated.
async function goToInstantiation(h) {
  await showScopeAt(h.parent, h.parent_path, h.loc?.line);
  status(`${h.path}: instantiated at ${h.loc ? `${basename(h.loc.file)}:${h.loc.line}` : "?"} in ${h.parent_path}`, false);
}
/// A double-click on a Module's name: where it is instantiated. More than one place: listed in
/// Messages to choose from, and the first shown.
async function showInstancesOf(module) {
  const all = await call("instances_of", { module });
  // A Top is not instantiated in the design.
  const list = all.filter((h) => h.parent_path);
  if (!list.length) {
    logMsg(all.length ? `${module} is a Top: it is not instantiated in another Module` : `${module} is not instantiated in the design`, { level: "warn", show: true });
    return;
  }
  const items = list.map((h) => ({
    kind: h.kind, label: h.path, detail: h.loc ? `${basename(h.loc.file)}:${h.loc.line}` : "",
    title: `Instantiated in ${h.parent_path}${h.loc ? ` at ${h.loc.file}:${h.loc.line}` : ""}`,
    act: () => goToInstantiation(h),
  }));
  if (list.length === 1) {
    logMsg(`${module}: instantiated once`, { level: "result", items });
    await goToInstantiation(list[0]);
  } else {
    const el = logMsg(`${module}: instantiated in ${list.length} places; showing the first, click another to go there`, { level: "result", items, show: true });
    el.querySelector(".hit")?.classList.add("active");
    await goToInstantiation(list[0]);
    status(`${module}: ${list.length} Instances, listed in Messages; showing ${list[0].path}`, false);
  }
}
/// A double-click on an Instance's name in its parent's source: into the Instance, at its
/// Module's definition. If a generate loop makes several, they are listed to choose from, and
/// the first is opened.
async function enterInstance(name) {
  const list = st.insts.get(name) ?? [];
  const go = async (n) => { const id = await revealScope(n.path); if (id != null) await selectScope(id); };
  if (list.length > 1) {
    const el = logMsg(`${name}: ${list.length} Instances (one per generate iteration); showing the first, click another to open it`, {
      level: "result", show: true,
      items: list.map((n) => ({ kind: n.kind, label: n.path, detail: n.def_name ?? "", act: () => go(n) })),
    });
    el.querySelector(".hit")?.classList.add("active");
  }
  if (list.length) await go(list[0]);
}

// ---------- finding names in the whole design ----------
const FIND_LIMIT = 200;
async function findNames(query) {
  query = query.trim();
  if (!query) return;
  const f = await call("find_names", { query, limit: FIND_LIMIT });
  const items = [
    ...f.scopes.map((h) => ({
      kind: h.kind === "generate" ? "generate" : h.kind, label: h.path, detail: h.def_name ?? "",
      act: async () => { const id = await revealScope(h.path); if (id != null) await selectScope(id, { atInstantiation: true }); },
    })),
    ...f.signals.map((g) => ({
      kind: g.kind === "parameter" ? "param" : g.direction ?? "signal", label: g.path, detail: g.ty,
      title: "Click: go to its declaration. Double-click: add it to the waveform.",
      act: () => jumpToSignal(g.id), dbl: () => addSignal(g.id),
    })),
  ];
  const more = (n, shown) => (n > shown ? ` (first ${shown} shown)` : "");
  const text = `Find "${query}": ${f.scope_count} scope(s)${more(f.scope_count, f.scopes.length)}, ${f.signal_count} signal(s)${more(f.signal_count, f.signals.length)}`;
  if (!items.length) { logMsg(text, { level: "warn" }); status(`Nothing named like "${query}"`, false); return; }
  logMsg(text, { level: "result", items, show: items.length > 1 });
  status(text, false);
  if (items.length === 1) items[0].act();
}
$("hier-find").addEventListener("keydown", (e) => {
  if (e.key === "Enter") findNames(e.target.value);
  if (e.key === "Escape") e.target.value = "";
});

// ---------- find in the source, go to a line ----------
// Matches are shown with the CSS Custom Highlight API: they may span the syntax colouring's
// elements; the values printed in the source are not searched.
const find = { ranges: [], idx: -1 };
// The same two Highlights all along, emptied and filled: WebKitGTK leaves old matches painted
// when a Highlight is replaced by a new one.
const findHl = { all: new Highlight(), cur: new Highlight() };
CSS.highlights.set("find", findHl.all);
CSS.highlights.set("find-cur", findHl.cur);
/// The text of a source line's code and, for each character, its text node and offset.
function lineText(code) {
  const nodes = [];
  let text = "";
  const walk = document.createTreeWalker(code, NodeFilter.SHOW_TEXT, {
    acceptNode: (n) => (n.parentElement.closest(".ann") ? NodeFilter.FILTER_REJECT : NodeFilter.FILTER_ACCEPT),
  });
  for (let n = walk.nextNode(); n; n = walk.nextNode()) { nodes.push([n, text.length]); text += n.data; }
  return { text, nodes };
}
function rangeIn(nodes, a, b) {
  const at = (k, end) => {
    for (let i = nodes.length - 1; i >= 0; i--) {
      const [n, off] = nodes[i];
      if (k > off || (k === off && !end) || i === 0) return [n, Math.min(k - off, n.data.length)];
    }
  };
  const r = new Range();
  r.setStart(...at(a, false));
  r.setEnd(...at(b, true));
  return r;
}
function findRegex() {
  const q = $("find-input").value;
  if (!q || /^:\d*$/.test(q)) return null;
  const body = q.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  return new RegExp($("find-word").checked ? `\\b${body}\\b` : body, $("find-case").checked ? "g" : "gi");
}
/// Finds the matches again (after typing, or a new source); `jump`: show the current one.
function findUpdate(jump) {
  const re = findRegex();
  find.ranges = [];
  if (re) {
    for (const ln of $("source").querySelectorAll(".ln")) {
      const code = ln.lastElementChild;
      const { text, nodes } = lineText(code);
      if (!nodes.length) continue;
      for (const m of text.matchAll(re)) if (m[0].length) find.ranges.push(rangeIn(nodes, m.index, m.index + m[0].length));
    }
  }
  if (find.idx >= find.ranges.length) find.idx = find.ranges.length - 1;
  if (jump && find.ranges.length) {
    // The first match from the line shown at the top (or the highlighted line).
    const from = Number($("source").querySelector(".ln.hl")?.dataset.line ?? 0);
    const i = find.ranges.findIndex((r) => Number(r.startContainer.parentElement.closest(".ln").dataset.line) >= from);
    find.idx = i < 0 ? 0 : i;
  }
  findShow(jump);
}
function findShow(scroll) {
  findHl.all.clear();
  findHl.cur.clear();
  const n = find.ranges.length, q = $("find-input").value;
  $("find-count").textContent = !q || /^:/.test(q) ? "" : n ? `${find.idx + 1}/${n}` : "no match";
  $("find-count").classList.toggle("none", !!q && !/^:/.test(q) && !n);
  if (!n || $("find-bar").hidden) return;
  for (const r of find.ranges) findHl.all.add(r);
  const cur = find.ranges[find.idx];
  if (!cur) return;
  findHl.cur.add(cur);
  if (scroll) cur.startContainer.parentElement.closest(".ln").scrollIntoView({ block: "center" });
}
function findStep(d) {
  const n = find.ranges.length;
  if (!n) return;
  find.idx = (find.idx + d + n) % n;
  findShow(true);
}
/// What the source's bar is open for: "find" text, a "line" to go to, or null (closed).
let findMode = null;
function openFind(text) {
  findMode = "find";
  $("find-bar").hidden = false;
  $("find-bar").classList.remove("line");
  const inp = $("find-input");
  if (text != null) inp.value = text;
  inp.focus();
  inp.select();
  findUpdate(true);
}
/// The bar for a line number: its own box, so the text being found stays as it was.
function openGoto() {
  findMode = "line";
  $("find-bar").hidden = false;
  $("find-bar").classList.add("line");
  findHl.all.clear();
  findHl.cur.clear();
  const last = $("source").querySelectorAll(".ln").length;
  $("goto-range").textContent = last ? `1–${last}` : "";
  const inp = $("goto-input");
  inp.focus();
  inp.select();
}
$("goto-input").addEventListener("keydown", (e) => {
  if (e.key === "Escape") { e.preventDefault(); closeFind(); return; }
  if (e.key !== "Enter") return;
  e.preventDefault();
  const n = parseInt(e.target.value.trim().replace(/^:/, ""), 10);
  if (n > 0) goToLine(n);
});
function closeFind() {
  findMode = null;
  $("find-bar").hidden = true;
  $("find-bar").classList.remove("line");
  findHl.all.clear();
  findHl.cur.clear();
}
$("find-input").addEventListener("input", () => findUpdate(true));
$("find-input").addEventListener("keydown", (e) => {
  if (e.key === "Escape") { e.preventDefault(); closeFind(); return; }
  if (e.key !== "Enter") return;
  e.preventDefault();
  const m = /^:(\d+)$/.exec(e.target.value.trim());
  if (m) { goToLine(Number(m[1])); return; }
  findStep(e.shiftKey ? -1 : 1);
});
for (const id of ["find-case", "find-word"]) $(id).onchange = () => findUpdate(true);
$("find-next").onclick = () => findStep(1);
$("find-prev").onclick = () => findStep(-1);
$("find-close").onclick = closeFind;
function goToLine(n) {
  const last = $("source").querySelectorAll(".ln").length;
  if (!last) return;
  n = Math.max(1, Math.min(last, n));
  navLeave();
  scrollToLine(n);
  navPush();
  status(`Line ${n}`, false);
}
document.addEventListener("keydown", (e) => {
  if (!e.ctrlKey || e.shiftKey || e.altKey) return;
  const k = e.key.toLowerCase();
  if (k === "f") {
    e.preventDefault();
    // The text selected in the source, if any, is what to find.
    const sel = window.getSelection();
    const picked = sel && !sel.isCollapsed && $("source").contains(sel.anchorNode) ? sel.toString().split("\n")[0] : null;
    openFind(picked);
  } else if (k === "g") {
    e.preventDefault();
    openGoto();
  }
});
// A double-click on a Signal adds it to the waveform; on a Module's name goes to where it is
// instantiated; on an Instance's name goes to its Module's definition.
$("source").addEventListener("dblclick", (e) => {
  const d = e.target.dataset ?? {};
  if (d.signal) addSignal(Number(d.signal));
  else if (d.module || d.inst) {
    window.getSelection()?.removeAllRanges(); // not the word the double-click selected
    if (d.module) showInstancesOf(d.module); else enterInstance(d.inst);
  }
});

// ---------- selection ----------
/// `rows`: whether the waveform's selected rows become this signal's.
function selectSignal(id, from, rows = true) {
  st.selected = id;
  if (from === "rtl" || st.sync.selection) {
    markSelectedInSource();
    $("signals").querySelectorAll(".sigrow").forEach((e) => e.classList.toggle("selected", Number(e.dataset.signal) === id));
  }
  if (rows && (from === "wave" || st.sync.selection)) {
    // Of several rows of the signal, one: each is its own (Delete takes only the one selected).
    const mine = [...st.tracks.keys()].filter((i) => st.tracks[i].row.id === id);
    const sel = mine.filter((i) => st.selectedRows.has(i));
    st.selectedRows = new Set(sel.length ? sel : mine.slice(0, 1));
    renderWaveRows();
  }
}

/// RTL side of a waveform → RTL link: reveal the Signal's Instance and its declaration.
async function jumpToSignal(signalId) {
  const t = await call("signal_target", { signal: signalId });
  if (!t) return;
  const scope = await revealScope(t.scope_path);
  if (scope != null) await markScope(scope);
  await showSource(t.scope, t.loc?.line);
  selectSignal(signalId, "rtl");
  status(`${t.path}  →  ${t.loc ? `${t.loc.file}:${t.loc.line}` : "no source location"}`);
}

// ---------- waveform ----------
// ---------- background jobs ----------
// Reads of the Waveform File that may take long run on their own threads and end with an event
// carrying the job id. A fast job can end before the call that started it returns its id: such
// events wait here until the caller asks for them.
const earlyDone = new Map();
function onJobDone(event, handle) {
  // An event holds one result, or the rows of a batch (a list).
  window.__TAURI__.event.listen(event, (e) => {
    for (const p of Array.isArray(e.payload) ? e.payload : [e.payload]) {
      if (handle(p)) continue;
      earlyDone.set(`${p.id}:${p.key ?? ""}`, p);
      // Keep enough for the largest batch (oldest go first).
      if (earlyDone.size > 20000) earlyDone.delete(earlyDone.keys().next().value);
    }
  });
}
function takeEarly(id, key = "") {
  const d = earlyDone.get(`${id}:${key}`);
  earlyDone.delete(`${id}:${key}`);
  return d;
}

// ---------- waveform rows: Tracks read in the background ----------
// A row keeps drawing what it has while a new window is read; a new row shows "loading".
let nextTrackKey = 0;
// Rows fetched together are read in one job, in one pass over the file.
async function fetchTracks(ts, view = viewReq()) {
  if (!ts.length) return;
  for (const t of ts) await makeKids(t);
  ts = withKids(ts);
  const rows = ts.map((t) => ({ key: t.key, signal: t.row.id, fields: !t.slice && !!(t.expanded || t.fields), slice: t.slice }));
  const r = await call("fetch_tracks", { rows, radix: st.radix, view });
  ts.forEach((t, i) => {
    if (r.data[i]) { applyTrack(t, r.data[i]); return; }
    t.loading = { id: r.id, progress: 0 };
    const early = takeEarly(r.id, t.key);
    if (early) trackDone(early);
  });
}
function applyTrack(t, d) {
  t.track = d.track;
  if (d.fields) t.fields = d.fields;
  t.loading = null;
}
let renderQueued = false;
function renderSoon() {
  if (renderQueued) return;
  renderQueued = true;
  requestAnimationFrame(() => { renderQueued = false; renderWaveRows(); });
}
function trackDone(d) {
  const t = withKids(st.tracks).find((x) => x.key === d.key);
  if (!t || !t.loading || t.loading.id !== d.id) return false;
  if (d.cancelled) t.loading = null; else applyTrack(t, d.data);
  // A batch ends with one event per row: render once for all of them.
  renderSoon();
  return true;
}
onJobDone("track-done", trackDone);
setInterval(async () => {
  if (!withKids(st.tracks).some((t) => t.loading)) return;
  const list = await invoke("track_progress").catch(() => []);
  const byKey = new Map(list);
  for (const t of withKids(st.tracks)) if (t.loading && byKey.has(t.key)) t.loading.progress = byKey.get(t.key);
  drawWaves();
}, 150);

// ---------- rows that open: a vector or array to one dimension's elements, a struct to its fields ----------
// A row's elements are rows of their own below it, `kids`: Signals (an unpacked array's elements)
// or bits of its Signal (`slice`), and open in turn. `suffix`: what they add to the row's name.
const newTrack = (row, more = {}) => ({ key: `t${++nextTrackKey}`, row, track: { changes: [], wave_path: null }, expanded: false, fields: null, kids: null, value: null, loading: null, ...more });
const MAX_KIDS = 4096;
const rangesOf = (text) => [...text.matchAll(/\[(-?\d+):(-?\d+)\]/g)].map((m) => [Number(m[1]), Number(m[2])]);
/// {unpacked, packed}: the ranges of row `t`, outermost first.
function dimsOf(t) {
  if (t.slice) return { unpacked: [], packed: t.packed };
  const [u, p = ""] = (t.row.dims ?? "").split("|");
  return { unpacked: rangesOf(u), packed: rangesOf(p) };
}
const dimsText = (t) => { const d = dimsOf(t); return [...d.unpacked, ...d.packed].map(([l, r]) => `[${l}:${r}]`).join(""); };
const rangeSize = ([l, r]) => Math.abs(l - r) + 1;
/// How row `t` opens: "elements" (Signals), "fields" (of a struct), "bits", or null.
function opens(t) {
  const d = dimsOf(t);
  if (!t.slice && t.row.elements.length && (d.unpacked.length || !t.row.bound)) return "elements";
  if (!t.slice && t.row.is_struct) return "fields";
  const n = d.unpacked.length || !d.packed.length ? 0 : rangeSize(d.packed[0]);
  return n > 1 && n <= MAX_KIDS ? "bits" : null;
}
/// Makes the elements of `t`, when it is open, and of those of them that are.
async function makeKids(t) {
  if (!t.expanded) return;
  const how = opens(t);
  if (!t.kids && how === "elements") {
    const rows = await call("signal_rows", { signals: t.row.elements });
    t.kids = rows.filter(Boolean).map((row) => newTrack(row, { suffix: (t.suffix ?? "") + row.path.slice(t.row.path.length) }));
  } else if (!t.kids && how === "bits") {
    const [[l, r], ...packed] = dimsOf(t).packed;
    const width = packed.reduce((n, d) => n * rangeSize(d), 1), kids = [];
    for (let i = Math.min(l, r); i <= Math.max(l, r); i++) {
      const slice = { lsb: (t.slice?.lsb ?? 0) + Math.abs(i - r) * width, width };
      kids.push(newTrack(t.row, { slice, packed, suffix: `${t.suffix ?? ""}[${i}]` }));
    }
    t.kids = kids;
  }
  for (const k of t.kids ?? []) await makeKids(k);
}
/// Rows `ts` and the elements shown below them.
function withKids(ts) {
  return ts.flatMap((t) => (t.expanded && t.kids ? [t, ...withKids(t.kids)] : [t]));
}
async function toggleRow(t) {
  if (!opens(t)) return;
  t.expanded = !t.expanded;
  if (t.expanded) { await fetchTracks([t]); await refreshValues(); }
  renderWaveRows();
}

/// Adds a row for each of `ids` (an array without data of its own is opened to its elements) and
/// reads them together.
async function addSignals(ids, { fetch = true } = {}) {
  // A Session being restored is not an edit to undo.
  if (fetch && ids.length) remember();
  const added = [];
  // Rows are asked for together: one call for many signals.
  const rowsOf = (list) => (list.length ? call("signal_rows", { signals: list }) : []);
  const push = async (row) => {
    if (!row) return;
    // An array too large to list its elements: the user picks which.
    if (row.lazy_range && !row.bound) { for (const e of await rowsOf(await pickElements(row))) await push(e); return; }
    const t = newTrack(row);
    t.expanded = fetch && !row.bound && row.elements.length > 0;
    st.tracks.push(t);
    added.push(t);
  };
  for (const row of await rowsOf(ids)) await push(row);
  // Rows added while Messages is up: show them.
  if (added.length && $("wave-pane").classList.contains("messages")) showTab("wave");
  renderWaveRows();
  if (!fetch || !added.length) return added;
  await fetchTracks(added);
  await refreshValues();
  renderWaveRows();
  const row = added[0].row;
  status(added.length > 1 ? `Added ${added.length} signals` : row.bound || row.elements.length ? `Added ${row.path}` : `${row.path} is Unbound: no data in the Waveform File`);
  return added;
}
const addSignal = (id) => addSignals([id]);

/// Asks which elements of a large array to add ("lo:hi" or one index); at most 1024 at a time.
const MAX_PICK = 1024;
async function pickElements(row) {
  const [lo, hi] = row.lazy_range;
  $("range-title").textContent = `Elements of ${row.path}`;
  $("range-hint").textContent = `${hi - lo + 1} elements, [${lo}:${hi}]. Give one index or a range a:b (at most ${MAX_PICK}).`;
  $("range-input").value = `${lo}:${Math.min(hi, lo + 15)}`;
  const dlg = $("range-dialog");
  dlg.showModal();
  await new Promise((done) => dlg.addEventListener("close", done, { once: true }));
  if (dlg.returnValue !== "ok") return [];
  const m = $("range-input").value.trim().match(/^(-?\d+)(?:\s*:\s*(-?\d+))?$/);
  if (!m) { status(`Not an index or a range: ${$("range-input").value}`); return []; }
  let a = Number(m[1]), b = m[2] === undefined ? a : Number(m[2]);
  if (a > b) [a, b] = [b, a];
  a = Math.max(a, lo); b = Math.min(b, hi, a + MAX_PICK - 1);
  if (a > b) { status(`Outside [${lo}:${hi}]`); return []; }
  const paths = [];
  for (let i = a; i <= b; i++) paths.push(`${row.path}[${i}]`);
  return (await call("signals_by_path", { paths })).filter((id) => id != null);
}

/// The window the waveform shows, at its pixel resolution; tracks are fetched for it.
function viewReq() {
  const px = Math.max(1, Math.round($("wave-canvas-wrap").clientWidth || 1000));
  return { t0: Math.max(0, Math.floor(st.view.t0)), t1: Math.ceil(st.view.t1), px };
}

// One refetch at a time; requests meanwhile are merged into one more, for the latest view.
let refetching = null, refetchAgain = false;
async function refetchTracks() {
  if (refetching) { refetchAgain = true; return refetching; }
  refetching = (async () => {
    // Asked again at any point of a pass (also while the values are read): one more pass.
    do {
      refetchAgain = false;
      await fetchTracks(st.tracks, viewReq());
      await refreshValues();
      renderWaveRows();
    } while (refetchAgain);
  })();
  try { await refetching; } finally { refetching = null; }
}

/// A row of a signal (not a group's header, a struct field or an element of a row).
const isTrack = (r) => !!(r && r.t && !r.field);
/// Values at the Cursor for the value column (the Cursor may lie outside the drawn window).
async function refreshValues() {
  if (!st.tracks.length) return;
  const ts = withKids(st.tracks);
  const vals = await call("values_at", { signals: ts.map((t) => t.row.id), slices: ts.map((t) => t.slice ?? null), time: Math.round(st.cursor), radix: st.radix });
  ts.forEach((t, i) => (t.value = vals[i]));
}

// Redraw at once with the data at hand; fetch the new window once the view settles.
let refetchTimer = null;
function viewChanged() {
  drawWaves();
  clearTimeout(refetchTimer);
  refetchTimer = setTimeout(refetchTracks, 40);
}

/// Flattened visible rows: a header for each group, tracks (not those of a collapsed group), plus
/// the fields or elements of those open (`field`: what the row is of its track; `sub`: the element).
function visibleRows() {
  const rows = [];
  let last = null;
  st.tracks.forEach((t, i) => {
    if (t.group !== last) {
      last = t.group;
      if (t.group) rows.push({ head: t.group, name: t.group.name, changes: [], width: 0 });
    }
    if (t.group?.collapsed) return;
    rows.push({ ti: i, name: t.row.path, changes: t.track.changes, width: t.row.width, t });
    const below = (p, depth) => {
      if (!p.expanded) return;
      const how = opens(p);
      if (how === "fields") for (const [n, ch] of p.fields ?? []) rows.push({ ti: i, field: n, name: n, changes: ch, width: 2, depth, t });
      else if (how) for (const k of p.kids ?? []) {
        rows.push({ ti: i, field: k.suffix, sub: k, name: k.suffix, changes: k.track.changes, width: k.slice?.width ?? k.row.width, depth, t });
        below(k, depth + 1);
      }
    };
    below(t, 1);
  });
  return rows;
}

function valueAt(changes, time) {
  let lo = 0, hi = changes.length - 1, ans = -1;
  while (lo <= hi) { const m = (lo + hi) >> 1; if (changes[m].time <= time) { ans = m; lo = m + 1; } else hi = m - 1; }
  return ans < 0 ? null : changes[ans];
}

/// A row's text in the names column: its path, or (hierarchy hidden) the signal's own name.
const rowName = (r) => (r.field && !r.sub ? `.${r.name}` : (cfg.wavePath ? r.t.row.path : r.t.row.name) + (r.sub ? r.sub.suffix : ""));
/// The ranges shown after it, and "no data".
function rowRanges(r) {
  if (r.field && !r.sub) { const n = r.changes[0]?.bits.length ?? 0; return n > 1 ? `[${n - 1}:0]` : ""; }
  const t = r.sub ?? r.t;
  return dimsText(t) + (t.row.bound || t.row.elements.length ? "" : " (no data)");
}
/// The row to open or close, when `r` is one that opens.
const rowOpens = (r) => { const t = r.sub ?? (r.field ? null : r.t); return t && opens(t) ? t : null; };
const twistRoom = (r) => 4 + 12 * (r.depth ?? 0) + (rowOpens(r) ? 16 : 0);
// The names' scroll bar, under their column: how far it goes is how wide the longest name is.
const measure = document.createElement("canvas").getContext("2d");
function updateNamesScroll() {
  const cs = getComputedStyle($("wave-names"));
  measure.font = `${cs.fontWeight} ${cs.fontSize} ${cs.fontFamily}`;
  let wide = 0;
  // Beside the text: the row's padding, the arrow at its left.
  for (const r of shownRows) if (!r.head) wide = Math.max(wide, measure.measureText(rowName(r) + rowRanges(r)).width + twistRoom(r) + 8);
  const bar = $("names-scroll");
  bar.firstElementChild.style.width = `${Math.ceil(wide)}px`;
  bar.hidden = wide <= $("wave-head-names").offsetWidth;
  // Names end at the right: the end is what is seen first, and how far from it the bar is stays.
  if (bar.hidden) namesBack = 0;
  bar.scrollLeft = Math.max(0, bar.scrollWidth - bar.clientWidth - namesBack);
  scrollNames();
  $("wave-hscroll").hidden = bar.hidden && $("hscroll-track").hidden;
}
let namesBack = 0; // how far the bar is from its right end
function scrollNames() {
  const bar = $("names-scroll");
  namesBack = bar.hidden ? 0 : Math.max(0, bar.scrollWidth - bar.clientWidth - bar.scrollLeft);
  document.documentElement.style.setProperty("--names-x", `${namesBack}px`);
}
$("names-scroll").addEventListener("scroll", scrollNames);
$("wave-names").addEventListener("wheel", (e) => {
  const d = e.shiftKey ? e.deltaY || e.deltaX : e.deltaX;
  if (!d) return;
  e.preventDefault();
  $("names-scroll").scrollLeft += d;
}, { passive: false });
$("wave-hscroll").hidden = false; // each bar in it hides on its own

/// The names and values columns. Only the rows scrolled into view (and a margin) are made: a
/// list of thousands of rows would take long to build on every Cursor move.
let shownRows = [], shownRange = [0, 0];
let rowAnchor = null; // the track a Shift+click selects from
function renderWaveRows() {
  shownRows = visibleRows();
  const h = `${shownRows.length * ROW_H}px`;
  $("wave-names").style.height = h; $("wave-values").style.height = h;
  $("wave-empty").hidden = shownRows.length > 0;
  renderRowWindow(true);
  drawWaves();
  updateNamesScroll();
}
const ROW_MARGIN = 30;
function renderRowWindow(force = false) {
  const body = $("wave-body");
  const first = Math.max(0, Math.floor(body.scrollTop / ROW_H) - ROW_MARGIN);
  const last = Math.min(shownRows.length, Math.ceil((body.scrollTop + body.clientHeight) / ROW_H) + ROW_MARGIN);
  if (!force && first >= shownRange[0] && last <= shownRange[1]) return;
  // Some more than needed, so a short scroll needs no new rows.
  const [a, b] = force ? [first, last] : [Math.max(0, first - ROW_MARGIN), Math.min(shownRows.length, last + ROW_MARGIN)];
  shownRange = [a, b];
  const names = $("wave-names"), vals = $("wave-values");
  const nf = document.createDocumentFragment(), vf = document.createDocumentFragment();
  for (let i = a; i < b; i++) {
    const r = shownRows[i];
    if (r.head) { groupRow(r.head, i, nf, vf); continue; }
    const sel = st.selectedRows.has(r.ti) && !r.field;
    const n = document.createElement("div");
    n.className = "row" + (r.field ? " field" : "") + (r.t.group ? " ingroup" : "") + (sel ? " selected" : "") + (r.field || r.t.row.bound || r.t.row.elements.length ? "" : " nodata");
    n.dataset.i = i;
    n.style.top = `${i * ROW_H}px`;
    const open = rowOpens(r);
    const twist = open ? `<span class="twist" style="left:${4 + 12 * (r.depth ?? 0)}px">${open.expanded ? "▾" : "▸"}</span>` : "";
    n.innerHTML = `${twist}<span class="nm">${esc(rowName(r))}<span class="dims">${esc(rowRanges(r))}</span></span>`;
    n.title = r.sub ? r.t.row.path + r.sub.suffix : r.field ? r.name : `${r.t.row.path}${r.t.track.wave_path && r.t.track.wave_path !== r.t.row.path ? `\nwave: ${r.t.track.wave_path}` : ""}`;
    if (!r.field) {
      n.onmousedown = (e) => {
        // A selected row takes the other selected rows with it.
        const ts = st.selectedRows.has(r.ti) ? selectedTracks() : [r.t];
        startDrag(e, { kind: "wave", signal: r.t.row.id, tracks: ts, label: ts.length > 1 ? `${ts.length} rows` : r.t.row.path });
      };
      n.onclick = (e) => {
        if (e.target.classList.contains("twist")) return toggleRow(r.t);
        // Ctrl adds or takes away a row, Shift selects the rows from the last one clicked.
        if (e.shiftKey && rowAnchor != null && st.tracks.includes(rowAnchor)) {
          const [a, b] = [st.tracks.indexOf(rowAnchor), r.ti].sort((x, y) => x - y);
          st.selectedRows = new Set(Array.from({ length: b - a + 1 }, (_, k) => a + k));
        } else if (e.ctrlKey) {
          st.selectedRows.has(r.ti) ? st.selectedRows.delete(r.ti) : st.selectedRows.add(r.ti);
          rowAnchor = r.t;
        } else { st.selectedRows = new Set([r.ti]); rowAnchor = r.t; }
        selectSignal(r.t.row.id, "wave", false);
        renderWaveRows();
      };
      // One that opens does; a single bit goes to its declaration.
      n.ondblclick = (e) => { if (e.target.classList.contains("twist")) return; if (open) toggleRow(open); else jumpToSignal(r.t.row.id); };
    } else if (open) {
      n.onclick = (e) => { if (e.target.classList.contains("twist")) toggleRow(open); };
      n.ondblclick = (e) => { if (!e.target.classList.contains("twist")) toggleRow(open); };
    }
    nf.appendChild(n);
    const v = document.createElement("div");
    v.className = "row" + (sel ? " selected" : "");
    v.style.top = n.style.top;
    v.textContent = r.sub ? (r.sub.value ?? "") : r.field ? (valueAt(r.changes, st.cursor)?.text ?? "") : (r.t.value ?? "");
    vf.appendChild(v);
  }
  names.replaceChildren(nf); vals.replaceChildren(vf);
}

/// The header of group `g` at row `i`: a click selects its rows, the arrow folds it.
function groupRow(g, i, nf, vf) {
  const members = st.tracks.filter((t) => t.group === g);
  const sel = members.length && members.every((t) => st.selectedRows.has(st.tracks.indexOf(t)));
  const n = document.createElement("div");
  n.className = "row group" + (sel ? " selected" : "");
  n.dataset.i = i;
  n.style.top = `${i * ROW_H}px`;
  n.innerHTML = `<span class="twist">${g.collapsed ? "▸" : "▾"}</span>${esc(g.name)} <span class="count">(${members.length})</span>`;
  n.title = `Group ${g.name}: ${members.length} rows. Double-click to rename; drag to move.`;
  n.onmousedown = (e) => { if (!e.target.classList.contains("twist")) startDrag(e, { kind: "wave", group: g, tracks: members, label: `${g.name} (${members.length} rows)` }); };
  n.onclick = (e) => {
    if (e.target.classList.contains("twist")) return toggleGroup(g);
    const idx = members.map((t) => st.tracks.indexOf(t));
    if (e.ctrlKey) for (const k of idx) st.selectedRows.add(k); else st.selectedRows = new Set(idx);
    renderWaveRows();
  };
  n.ondblclick = (e) => { if (!e.target.classList.contains("twist")) renameGroup(g); };
  nf.appendChild(n);
  const v = document.createElement("div");
  v.className = "row group" + (sel ? " selected" : "");
  v.style.top = n.style.top;
  vf.appendChild(v);
}

function canvasSetup(canvas, h) {
  const dpr = window.devicePixelRatio || 1;
  // Both canvases span the waveform column, whose width the wrapper defines.
  const w = $("wave-canvas-wrap").clientWidth;
  const ctx = canvas.getContext("2d");
  // A new size allocates a new bitmap: only when the size changes.
  if (canvas.width !== Math.round(w * dpr) || canvas.height !== Math.round(h * dpr)) {
    canvas.width = Math.round(w * dpr); canvas.height = Math.round(h * dpr);
    canvas.style.width = `${w}px`; canvas.style.height = `${h}px`;
  } else {
    ctx.setTransform(1, 0, 0, 1, 0, 0);
    ctx.clearRect(0, 0, canvas.width, canvas.height);
  }
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  return { ctx, w };
}
const xOf = (t, w) => ((t - st.view.t0) / (st.view.t1 - st.view.t0)) * w;
const tOf = (x, w) => st.view.t0 + (x / w) * (st.view.t1 - st.view.t0);

function drawLoading(ctx, rows, w, color, firstRow, lastRow) {
  rows.forEach((r, i) => {
    if (!isTrack(r) || !r.t.loading || i < firstRow || i > lastRow) return;
    const label = `loading ${Math.round((r.t.loading.progress || 0) * 100)}%`;
    const tw = ctx.measureText(label).width;
    const x = r.changes.length ? w - tw - 10 : 10;
    ctx.fillStyle = color("--bg");
    ctx.fillRect(x - 4, i * ROW_H + 3, tw + 8, ROW_H - 6);
    ctx.fillStyle = color("--dim");
    ctx.fillText(label, x, i * ROW_H + ROW_H / 2);
  });
}

let drawQueued = false;
$("wave-body").addEventListener("scroll", () => {
  renderRowWindow();
  if (drawQueued) return;
  drawQueued = true;
  requestAnimationFrame(() => { drawQueued = false; drawWaves(); });
});

// Draw time of the waveform, shown with Ctrl+Shift+F: the last frames' mean and worst.
let perf = null;
document.addEventListener("keydown", (e) => {
  if (e.ctrlKey && e.shiftKey && e.key.toLowerCase() === "f") { perf = perf ? null : []; $("perf").hidden = !perf; }
});
function drawWaves() {
  const t = performance.now();
  drawWavesNow();
  if (!perf) return;
  perf.push(performance.now() - t);
  if (perf.length > 60) perf.shift();
  const mean = perf.reduce((a, b) => a + b, 0) / perf.length;
  $("perf").textContent = `draw ${mean.toFixed(1)} ms (worst ${Math.max(...perf).toFixed(1)}) over ${perf.length} frames, ${visibleRows().length} rows`;
}
function drawWavesNow() {
  updateHScroll();
  const rows = visibleRows();
  const canvas = $("wave-canvas");
  // The canvas covers the visible part of the rows (it stays in view as they scroll); the rows
  // are drawn at their place in the whole list.
  const body = $("wave-body");
  // Below the last row the canvas still fills the pane, so a click there sets the Cursor too.
  const fullH = Math.max(rows.length * ROW_H, 40, body.clientHeight);
  $("wave-canvas-wrap").style.height = `${fullH}px`;
  const top = Math.min(body.scrollTop, Math.max(0, fullH - body.clientHeight));
  const viewH = Math.max(40, Math.min(fullH, body.clientHeight));
  const { ctx, w } = canvasSetup(canvas, viewH);
  ctx.translate(0, -top);
  const css = getComputedStyle(document.documentElement);
  const colors = {};
  const color = (n) => (colors[n] ??= css.getPropertyValue(n).trim());
  ctx.font = "11px 'DejaVu Sans Mono', monospace";
  ctx.textBaseline = "middle";
  // Only the rows scrolled into view are drawn.
  const firstRow = Math.floor(top / ROW_H) - 1, lastRow = Math.ceil((top + viewH) / ROW_H) + 1;
  rows.forEach((r, i) => {
    if (i < firstRow || i > lastRow) return;
    const y0 = i * ROW_H + 3, y1 = (i + 1) * ROW_H - 3, ym = (y0 + y1) / 2;
    if (r.head) { ctx.fillStyle = color("--panel"); ctx.fillRect(0, i * ROW_H, w, ROW_H); return; }
    if (st.selectedRows.has(r.ti) && !r.field) { ctx.fillStyle = color("--sel"); ctx.fillRect(0, i * ROW_H, w, ROW_H); }
    const ch = r.changes;
    if (!ch.length) return;
    for (let k = 0; k < ch.length; k++) {
      const a = Math.max(xOf(ch[k].time, w), -2);
      const b = Math.min(k + 1 < ch.length ? xOf(ch[k + 1].time, w) : xOf(st.info.end_time, w), w + 2);
      if (b < 0 || a > w) continue;
      const bits = ch[k].bits;
      if (ch[k].dense) {
        // More transitions than pixels: a filled band.
        ctx.fillStyle = color("--wave") + "66";
        ctx.fillRect(a, y0, Math.max(1, b - a), y1 - y0);
        continue;
      }
      const unk = /[xX]/.test(bits) ? "--x" : /[zZ]/.test(bits) ? "--z" : null;
      ctx.strokeStyle = color(unk || "--wave");
      ctx.beginPath();
      if (r.width === 1 && !unk) {
        const y = bits === "1" ? y0 : y1;
        ctx.moveTo(a, y); ctx.lineTo(b, y);
        if (k + 1 < ch.length && !ch[k + 1].dense && ch[k + 1].bits !== bits) { const yn = ch[k + 1].bits === "1" ? y0 : y1; ctx.lineTo(b, yn); }
        ctx.stroke();
      } else {
        const s = Math.min(3, (b - a) / 2);
        ctx.moveTo(a, ym); ctx.lineTo(a + s, y0); ctx.lineTo(b - s, y0); ctx.lineTo(b, ym); ctx.lineTo(b - s, y1); ctx.lineTo(a + s, y1); ctx.closePath();
        ctx.stroke();
        const txt = ch[k].text;
        const room = b - a - 8;
        if (room > 8) {
          ctx.fillStyle = color("--fg");
          const tw = ctx.measureText(txt).width;
          const shown = tw <= room ? txt : txt.slice(0, Math.max(1, Math.floor((room / tw) * txt.length) - 1)) + "…";
          ctx.fillText(shown, Math.max(a, 0) + 4 + Math.max(0, (Math.min(b, w) - Math.max(a, 0) - 8 - ctx.measureText(shown).width) / 2), ym);
        }
      }
    }
  });
  drawLoading(ctx, rows, w, color, firstRow, lastRow);
  for (const m of st.markers) { ctx.strokeStyle = color("--marker"); ctx.setLineDash([4, 3]); vline(ctx, xOf(m, w), viewH, top); }
  ctx.setLineDash([]);
  ctx.strokeStyle = color("--cursor");
  vline(ctx, xOf(st.cursor, w), viewH, top);
  drawRuler();
  const near = nearestMarker(st.cursor);
  const delta = near ? `   Cursor − M${near.i + 1} = ${signedTime(st.cursor - near.t)}` : "";
  $("cursor-info").textContent = `Cursor ${fmtTime(st.cursor)}${delta}   view ${fmtTime(st.view.t0)}–${fmtTime(st.view.t1)}`;
}
function vline(ctx, x, h, y = 0) { ctx.beginPath(); ctx.moveTo(x + 0.5, y); ctx.lineTo(x + 0.5, y + h); ctx.stroke(); }

function drawRuler() {
  const { ctx, w } = canvasSetup($("ruler"), 22);
  const span = st.view.t1 - st.view.t0;
  const target = span / Math.max(1, w / 90);
  const step = [1, 2, 5].map((m) => m * 10 ** Math.floor(Math.log10(target))).find((s) => s >= target) || 10 ** Math.ceil(Math.log10(target));
  ctx.font = "10px monospace"; ctx.textBaseline = "top";
  // Marker labels first, M1 M2… in time order, with the time between neighbours when it fits;
  // a time label that would run into one of them is left out.
  const css = getComputedStyle(document.documentElement);
  const mc = css.getPropertyValue("--marker").trim();
  const taken = [], labels = [];
  const label = (txt, x) => { const tw = ctx.measureText(txt).width; taken.push([x - 4, x + tw + 4]); labels.push([txt, x]); };
  st.markers.forEach((m, i) => {
    const x = xOf(m, w);
    if (i > 0) {
      const xp = xOf(st.markers[i - 1], w), txt = `Δ ${fmtTime(m - st.markers[i - 1])}`;
      const tw = ctx.measureText(txt).width;
      if (x - xp > tw + 40) label(txt, (xp + x - tw) / 2);
    }
    if (x < -20 || x > w + 2) return;
    ctx.strokeStyle = mc; vline(ctx, x, 22);
    label(`M${i + 1}`, x + 2);
  });
  ctx.strokeStyle = "#5a606b"; ctx.fillStyle = "#8a909b";
  for (let t = Math.ceil(st.view.t0 / step) * step; t <= st.view.t1; t += step) {
    const x = xOf(t, w), txt = fmtTime(t), tw = ctx.measureText(txt).width;
    ctx.beginPath(); ctx.moveTo(x + 0.5, 14); ctx.lineTo(x + 0.5, 22); ctx.stroke();
    if (!taken.some(([a, b]) => x + 2 < b && x + 2 + tw > a)) ctx.fillText(txt, x + 2, 2);
  }
  ctx.fillStyle = mc;
  for (const [txt, x] of labels) ctx.fillText(txt, x, 2);
  ctx.strokeStyle = "#ffd34f";
  vline(ctx, xOf(st.cursor, w), 22);
}

async function setCursor(t) {
  st.cursor = Math.max(0, Math.min(st.info?.end_time ?? 0, Math.round(t)));
  drawWaves();
  await refreshValues();
  renderWaveRows();
  if (st.sync.cursor) refreshAnnotations();
}

/// Keeps the Cursor visible after a jump.
function revealCursor() {
  const span = st.view.t1 - st.view.t0;
  if (st.cursor < st.view.t0 || st.cursor > st.view.t1) {
    st.view.t0 = Math.max(0, st.cursor - span / 2);
    st.view.t1 = st.view.t0 + span;
    viewChanged();
  }
}

function zoom(factor, center) {
  const span = st.view.t1 - st.view.t0;
  const c = center ?? st.cursor;
  const ns = Math.max(4, Math.min((st.info?.end_time || 1) * 1.05, span * factor));
  const r = (c - st.view.t0) / span;
  st.view.t0 = Math.max(0, c - r * ns);
  st.view.t1 = st.view.t0 + ns;
  viewChanged();
}

/// With Snap on, the change of row `r` nearest to `t` among those in view (else `t`).
function snapTime(t, r) {
  if (!cfg.snap || !r?.changes?.length) return t;
  let best = null;
  for (const c of r.changes) {
    if (c.time < st.view.t0 || c.time > st.view.t1) continue;
    if (best === null || Math.abs(c.time - t) < Math.abs(best - t)) best = c.time;
  }
  return best ?? t;
}

// A click on the waves sets the Cursor; a drag across them zooms to the span dragged over.
let zoomDrag = null; // {x0, t0, cursor0, rect, started}
$("wave-canvas").addEventListener("mousedown", (e) => {
  if (e.button !== 0) return;
  const c = e.currentTarget, w = c.clientWidth;
  const t = tOf(e.offsetX, w);
  if (e.shiftKey) { addMarker(t); return; }
  const row = Math.floor((e.offsetY + $("wave-body").scrollTop) / ROW_H);
  const r = visibleRows()[row];
  zoomDrag = { x0: e.clientX, t0: t, cursor0: st.cursor, rect: c.getBoundingClientRect(), started: false };
  setCursor(snapTime(t, r));
  if (isTrack(r)) { st.selectedRows = new Set([r.ti]); selectSignal(r.t.row.id, "wave"); }
});
document.addEventListener("mousemove", (e) => {
  const z = zoomDrag;
  if (!z) return;
  if (!z.started && Math.abs(e.clientX - z.x0) < 5) return;
  z.started = true;
  document.body.classList.add("zooming");
  const x = Math.max(z.rect.left, Math.min(z.rect.right, e.clientX));
  const [a, b] = [Math.min(z.x0, x), Math.max(z.x0, x)];
  const band = $("zoom-band"), body = $("wave-body").getBoundingClientRect();
  Object.assign(band.style, { left: `${a}px`, width: `${b - a}px`, top: `${body.top}px`, height: `${body.height}px` });
  z.t1 = tOf(x - z.rect.left, z.rect.width);
  band.firstChild.textContent = `${fmtTime(Math.min(z.t0, z.t1))} – ${fmtTime(Math.max(z.t0, z.t1))}`;
  band.hidden = false;
});
document.addEventListener("mouseup", () => {
  const z = zoomDrag;
  zoomDrag = null;
  if (!z || !z.started) return;
  $("zoom-band").hidden = true;
  document.body.classList.remove("zooming");
  // A drag is no click: the Cursor stays where it was.
  setCursor(z.cursor0);
  const [a, b] = [Math.min(z.t0, z.t1), Math.max(z.t0, z.t1)];
  if (b - a < 1) return;
  st.view = { t0: Math.max(0, a), t1: Math.max(a + 4, b) };
  viewChanged();
});
$("wave-canvas").addEventListener("wheel", (e) => {
  if (!e.ctrlKey && !e.shiftKey) return; // vertical scroll of the rows
  e.preventDefault();
  const w = e.currentTarget.clientWidth;
  if (e.ctrlKey) zoom(e.deltaY > 0 ? 1.25 : 0.8, tOf(e.offsetX, w));
  else {
    const span = st.view.t1 - st.view.t0;
    const d = (e.deltaY / 400) * span;
    st.view.t0 = Math.max(0, st.view.t0 + d);
    st.view.t1 = st.view.t0 + span;
    viewChanged();
  }
}, { passive: false });
// ---------- horizontal scroll bar ----------
// Shown unless the whole file is in view (Fit). The thumb's place and length are the view's
// within the file (or within the view, when it reaches past the end).
const MIN_THUMB = 16;
function hscrollGeom() {
  const span = st.view.t1 - st.view.t0, total = Math.max(st.info?.end_time ?? 0, st.view.t1, 1);
  const w = $("hscroll-track").clientWidth, tw = Math.min(w, Math.max(MIN_THUMB, (span / total) * w));
  return { span, total, w, tw, room: Math.max(0, total - span) };
}
function updateHScroll() {
  const fit = !st.info || (st.view.t0 <= 0 && st.view.t1 >= st.info.end_time);
  $("hscroll-track").hidden = fit;
  $("wave-hscroll").hidden = fit && $("names-scroll").hidden;
  if (fit) return;
  const { tw, w, room } = hscrollGeom(), thumb = $("hscroll-thumb");
  thumb.style.width = `${tw}px`;
  thumb.style.left = `${room ? (Math.min(st.view.t0, room) / room) * (w - tw) : 0}px`;
}
/// Shows the view from `t0`, the span unchanged, kept within the file.
function scrollViewTo(t0) {
  const { span, room } = hscrollGeom();
  st.view.t0 = Math.max(0, Math.min(room, t0));
  st.view.t1 = st.view.t0 + span;
  viewChanged();
}
let hscrollDrag = null; // {x0, t0}
$("hscroll-thumb").addEventListener("mousedown", (e) => {
  if (e.button !== 0) return;
  e.preventDefault(); e.stopPropagation();
  hscrollDrag = { x0: e.clientX, t0: st.view.t0 };
  e.currentTarget.classList.add("dragging");
});
document.addEventListener("mousemove", (e) => {
  if (!hscrollDrag) return;
  const { w, tw, room } = hscrollGeom();
  scrollViewTo(hscrollDrag.t0 + ((e.clientX - hscrollDrag.x0) / Math.max(1, w - tw)) * room);
});
document.addEventListener("mouseup", () => {
  if (!hscrollDrag) return;
  hscrollDrag = null;
  $("hscroll-thumb").classList.remove("dragging");
});
// A click beside the thumb moves the view a page that way.
$("hscroll-track").addEventListener("mousedown", (e) => {
  if (e.button !== 0 || e.target !== e.currentTarget) return;
  const before = e.clientX < $("hscroll-thumb").getBoundingClientRect().left;
  const { span } = hscrollGeom();
  scrollViewTo(st.view.t0 + (before ? -span : span) * 0.9);
});
$("hscroll-track").addEventListener("wheel", (e) => {
  e.preventDefault();
  const { span } = hscrollGeom();
  scrollViewTo(st.view.t0 + ((e.deltaY || e.deltaX) / 400) * span);
}, { passive: false });

$("zoom-in").onclick = () => zoom(0.5);
$("zoom-out").onclick = () => zoom(2);
$("zoom-fit").onclick = () => { st.view = { t0: 0, t1: Math.max(1, st.info?.end_time ?? 1) }; viewChanged(); };

function selectedTrack() { const i = [...st.selectedRows][0]; return i === undefined ? null : st.tracks[i]; }
// ---------- edge and value search ----------
// A search that reads the Waveform File runs in the background: the rest of the UI keeps
// working, it shows progress, and it can be cancelled (Cancel, Esc, or a new search).
let search = null; // { id, track, cursor, what }
async function startSearch(query, what) {
  const t = selectedTrack(); if (!t) return;
  const cursor = Math.round(st.cursor);
  const r = await call("start_search", { signal: t.row.id, time: cursor, query });
  if (r.done) { search = null; showSearching(); return finishSearch(r.time, what, t); }
  search = { id: r.id, track: t, cursor, what };
  showSearching();
  const early = takeEarly(r.id);
  if (early) searchDone(early);
}
async function finishSearch(time, what, t) {
  if (time != null) { await setCursor(time); revealCursor(); }
  else status(what === "edge" ? `No more changes of ${t.row.path} in that direction` : `"${what}" not found in ${t.row.path}`);
}
function showSearching() {
  $("searching").hidden = !search;
  if (!search) return;
  $("search-label").textContent = search.what === "edge" ? `Searching ${search.track.row.path}…` : `Finding "${search.what}"…`;
  $("search-progress").value = 0;
}
onJobDone("search-done", (d) => {
  if (!search || d.id !== search.id) return false;
  searchDone(d);
  return true;
});
async function searchDone(d) {
  const s = search;
  search = null;
  showSearching();
  if (d.cancelled) { status("Search cancelled"); return; }
  // The cursor was moved by hand meanwhile: report, do not jump.
  if (Math.round(st.cursor) !== s.cursor) { status(d.time != null ? `Found at ${fmtTime(d.time)} (cursor moved; not jumping)` : "Search finished: not found"); return; }
  await finishSearch(d.time, s.what, s.track);
}
setInterval(async () => {
  if (!search) return;
  const p = await invoke("search_progress").catch(() => null);
  if (p && search && p[0] === search.id) $("search-progress").value = p[1];
}, 150);
function cancelSearch() {
  if (search) invoke("cancel_search");
}
$("search-cancel").onclick = cancelSearch;
document.addEventListener("keydown", (e) => { if (e.key === "Escape" && search) cancelSearch(); });

$("edge-next").onclick = () => startSearch({ kind: "edge", forward: true }, "edge");
$("edge-prev").onclick = () => startSearch({ kind: "edge", forward: false }, "edge");
$("value-search").addEventListener("keydown", (e) => {
  if (e.key !== "Enter") return;
  const q = e.target.value.trim(); if (!q) return;
  startSearch({ kind: "value", text: q, radix: st.radix }, q);
});
function removeSelected() {
  if (!st.selectedRows.size) return;
  remember();
  for (const [i, t] of st.tracks.entries()) if (st.selectedRows.has(i) && t.loading) invoke("cancel_track", { key: t.key });
  st.tracks = st.tracks.filter((_, i) => !st.selectedRows.has(i));
  st.selectedRows.clear();
  renderWaveRows();
}
$("btn-remove").onclick = removeSelected;

// ---------- Markers ----------
function addMarker(t) {
  t = Math.round(t);
  if (st.markers.includes(t)) return;
  remember();
  st.markers.push(t);
  st.markers.sort((a, b) => a - b);
  drawWaves();
  status(`Marker M${st.markers.indexOf(t) + 1} at ${fmtTime(t)}`, false);
}
function removeMarker(t) {
  remember();
  st.markers = st.markers.filter((m) => m !== t);
  drawWaves();
}
function clearMarkers() {
  if (!st.markers.length) return;
  remember();
  st.markers = [];
  drawWaves();
}
/// The Marker nearest to `t`, with its place (M1 is 0), within `px` pixels when given.
function nearestMarker(t, px) {
  let best = null;
  st.markers.forEach((m, i) => { if (!best || Math.abs(m - t) < Math.abs(best.t - t)) best = { t: m, i }; });
  if (best && px != null) {
    const w = $("ruler").clientWidth || 1;
    if (Math.abs(xOf(best.t, w) - xOf(t, w)) > px) return null;
  }
  return best;
}
const signedTime = (d) => (d < 0 ? "−" : "+") + fmtTime(Math.abs(d));
$("ruler").addEventListener("contextmenu", (e) => {
  const t = tOf(e.offsetX, e.currentTarget.clientWidth);
  const near = nearestMarker(t, 6);
  const items = [["Add Marker at the Cursor", "M", () => addMarker(st.cursor)]];
  if (near) items.push([`Remove M${near.i + 1} (${fmtTime(near.t)})`, "", () => removeMarker(near.t)]);
  if (st.markers.length) items.push(["Remove all Markers", "", clearMarkers]);
  items.push(["Copy Cursor time", "", () => copyText(fmtTime(st.cursor), "Cursor time")]);
  showMenu(e, items);
});

// ---------- copy ----------
/// Puts `text` on the system clipboard (through the app: the webview refuses a copy that does not
/// come from a user gesture; the webview's own ways when the app cannot).
async function copyText(text, what) {
  let ok = false;
  try { await invoke("copy_text", { text }); ok = true; } catch {}
  if (!ok) try { await navigator.clipboard.writeText(text); ok = true; } catch {}
  if (!ok) {
    const ta = document.createElement("textarea");
    ta.value = text; ta.style.position = "fixed"; ta.style.opacity = "0";
    document.body.appendChild(ta); ta.select();
    try { ok = document.execCommand("copy"); } catch {}
    ta.remove();
  }
  const shown = text.length > 80 ? `${text.slice(0, 80)}…` : text;
  if (ok) status(`Copied ${what}: ${shown.replace(/\n/g, "  ")}`); else status(`Could not copy the ${what}`);
}
/// The selected rows as `path = value` lines, at the Cursor.
function copyRows() {
  const ts = st.tracks.filter((_, i) => st.selectedRows.has(i));
  if (!ts.length) return;
  copyText(ts.map((t) => `${t.row.path} = ${t.value ?? ""}`).join("\n"), ts.length > 1 ? `${ts.length} rows at ${fmtTime(st.cursor)}` : `at ${fmtTime(st.cursor)}`);
}

// ---------- find a row ----------
function findRow(back = false) {
  const test = nameTest($("row-find").value);
  const hits = [...st.tracks.keys()].filter((i) => test(st.tracks[i].row.path));
  if (!hits.length) { status(`No row matches "${$("row-find").value}"`, false); return; }
  // The next (previous) match after the selected row, wrapping around.
  const cur = st.selectedRows.size ? Math.max(...st.selectedRows) : back ? Infinity : -1;
  const ti = back ? (hits.findLast((i) => i < cur) ?? hits.at(-1)) : (hits.find((i) => i > cur) ?? hits[0]);
  st.selectedRows = new Set([ti]);
  if (st.tracks[ti].group) st.tracks[ti].group.collapsed = false;
  selectSignal(st.tracks[ti].row.id, "wave");
  renderWaveRows();
  const y = visibleRows().findIndex((r) => r.ti === ti && !r.field) * ROW_H, body = $("wave-body");
  if (y < body.scrollTop || y + ROW_H > body.scrollTop + body.clientHeight) body.scrollTop = y - body.clientHeight / 2;
  status(`Row ${hits.indexOf(ti) + 1} of ${hits.length}: ${st.tracks[ti].row.path}`, false);
}
$("row-find").addEventListener("keydown", (e) => {
  if (e.key === "Enter") findRow(e.shiftKey);
  if (e.key === "Escape") e.target.value = "";
});

// ---------- undo ----------
// Adding and removing rows and Marker changes can be undone. A step keeps the rows (the same
// objects, with what they had read) and the Markers before the change.
const undoStack = [], redoStack = [];
const UNDO_MAX = 100;
// Groups are kept as each row's group and each group's name.
const snapshot = () => ({ tracks: st.tracks.slice(), groups: st.tracks.map((t) => t.group), names: new Map(groupsOf().map((g) => [g, g.name])), markers: st.markers.slice() });
function remember() {
  undoStack.push(snapshot());
  if (undoStack.length > UNDO_MAX) undoStack.shift();
  redoStack.length = 0;
  undoButtons();
}
async function restoreStep(from, to, what) {
  const s = from.pop();
  if (!s) { status(`Nothing to ${what}`, false); return; }
  to.push(snapshot());
  const had = new Set(st.tracks), wasSel = selectedTracks();
  for (const t of st.tracks) if (!s.tracks.includes(t) && t.loading) invoke("cancel_track", { key: t.key });
  st.tracks = s.tracks;
  s.tracks.forEach((t, i) => (t.group = s.groups[i]));
  for (const [g, name] of s.names) g.name = name;
  st.markers = s.markers;
  // Rows brought back: selected, and read again for the current view and radix.
  const back = st.tracks.filter((t) => !had.has(t));
  for (const t of back) t.loading = { id: null, progress: 0 };
  if (back.length) selectTracks(back); else selectTracks(wasSel);
  undoButtons();
  renderWaveRows();
  if (back.length) { await fetchTracks(back); await refreshValues(); renderWaveRows(); }
  status(`${what[0].toUpperCase() + what.slice(1)}: ${st.tracks.length} rows, ${st.markers.length} Markers`, false);
}
const undo = () => restoreStep(undoStack, redoStack, "undo");
const redo = () => restoreStep(redoStack, undoStack, "redo");
function undoButtons() { $("btn-undo").disabled = !undoStack.length; $("btn-redo").disabled = !redoStack.length; }
undoButtons();
$("btn-undo").onclick = undo;
$("btn-redo").onclick = redo;

// Exit: File > Exit, Ctrl+Q and the window's X all ask first. Exit is the default (Enter), Esc or
// Cancel stays.
function askExit() {
  const d = $("exit-dialog");
  if (d.open) return;
  closeMenus();
  d.returnValue = "";
  d.showModal();
  $("exit-ok").focus();
}
/// The backend's side: told the question is asked (else it closes on its own), and the exit.
function closePrompt() { return invoke("close_prompt"); }
function exitApp() { return invoke("exit_app"); }
$("exit-dialog").addEventListener("close", () => { if ($("exit-dialog").returnValue === "exit") exitApp(); });
$("btn-exit").onclick = askExit;

// Help > About: the logo, the version and the build.
async function showAbout() {
  const a = await invoke("about_info");
  const webkit = /AppleWebKit\/([\d.]+)/.exec(navigator.userAgent)?.[1];
  const rows = [
    ["Version", a.version],
    ["Built", `${a.build_time} (${a.profile})`],
    ["Commit", a.commit],
    ["Platform", a.target],
    ["Tauri", a.tauri],
    ["WebKit", webkit ?? "unknown"],
    ["slang", a.slang],
    ["License", a.license],
    ["Home", a.homepage],
  ];
  $("about-table").innerHTML = rows.map(([k, v]) => `<tr><td>${esc(k)}</td><td>${esc(v)}</td></tr>`).join("");
  $("about-copy").onclick = () => { call("copy_text", { text: `muzio ${a.version}\n` + rows.slice(1).map(([k, v]) => `${k}: ${v}`).join("\n") }); status("About: copied", false); };
  $("about-dialog").showModal();
}
$("btn-about").onclick = showAbout;
window.__TAURI__.event.listen("close-requested", () => { closePrompt(); askExit(); });

// The menu bar: a click on a name opens its list (below it, kept in the window); while one is
// open, pointing at another name opens that one. A choice, a click elsewhere or Esc closes it.
const menus = [...document.querySelectorAll("#menubar .menu")];
function closeMenus() { for (const m of menus) { m.classList.remove("open"); m.querySelector(".menu-pop").hidden = true; } }
function openMenu(m) {
  closeMenus();
  m.classList.add("open");
  for (const k of ["undo", "redo"]) { const b = m.querySelector(`[data-act="${k}"]`); if (b) b.disabled = $(`btn-${k}`).disabled; }
  // A check by what is shown now: the bottom pane's tab, the source bar's use.
  const msgs = $("wave-pane").classList.contains("messages");
  const on = { "tab-wave": !msgs && !sourceOnly(), "tab-messages": msgs && !sourceOnly(), "source-only": sourceOnly(), find: findMode === "find", goto: findMode === "line" };
  for (const b of m.querySelectorAll("button.check")) b.classList.toggle("checked", !!on[b.dataset.act]);
  const pop = m.querySelector(".menu-pop"), r = m.getBoundingClientRect();
  pop.hidden = false;
  placeInWindow(pop, r.left, r.bottom);
}
for (const m of menus) {
  const top = m.querySelector(".menu-top");
  top.addEventListener("mousedown", (e) => { e.stopPropagation(); m.classList.contains("open") ? closeMenus() : openMenu(m); });
  top.addEventListener("mouseenter", () => { if (menus.some((o) => o.classList.contains("open")) && !m.classList.contains("open")) openMenu(m); });
  const pop = m.querySelector(".menu-pop");
  pop.addEventListener("mousedown", (e) => e.stopPropagation());
  // After the item's own handler (a checkbox toggles first).
  pop.addEventListener("click", (e) => { if (e.target.closest("button, input")) setTimeout(closeMenus); });
}
document.addEventListener("mousedown", closeMenus);
document.addEventListener("keydown", (e) => { if (e.key === "Escape" && menus.some((m) => m.classList.contains("open"))) { e.stopPropagation(); closeMenus(); } }, true);
const menuActs = {
  undo, redo,
  find: () => openFind(null),
  goto: openGoto,
  "tab-wave": () => { setSourceOnly(false); showTab("wave"); },
  "tab-messages": () => { setSourceOnly(false); showTab("messages"); },
  "source-only": () => setSourceOnly(!sourceOnly()),
};
for (const b of document.querySelectorAll("#menubar [data-act]")) b.onclick = () => menuActs[b.dataset.act]();
document.addEventListener("keydown", (e) => {
  if (["INPUT", "TEXTAREA", "SELECT"].includes(e.target.tagName) || !e.ctrlKey || e.altKey) return;
  const k = e.key.toLowerCase();
  if (k === "o" && !e.shiftKey) { e.preventDefault(); $("btn-open").click(); }
  else if (k === "s" && !e.shiftKey) { e.preventDefault(); $("btn-save").click(); }
  else if (k === "q" && !e.shiftKey) { e.preventDefault(); askExit(); }
  else if (k === "z" && !e.shiftKey) { e.preventDefault(); undo(); }
  else if (k === "y" || (k === "z" && e.shiftKey)) { e.preventDefault(); redo(); }
  // Ctrl+C on selected rows, unless text is selected (the source's).
  else if (k === "c" && !e.shiftKey && st.selectedRows.size && !window.getSelection()?.toString()) { e.preventDefault(); copyRows(); }
});
document.addEventListener("keydown", (e) => {
  if (e.target.tagName === "INPUT") return;
  if (e.key === "Delete") removeSelected();
  // H: the hierarchy in the waveform's names, shown or not.
  if ((e.key === "h" || e.key === "H") && !e.ctrlKey && !e.altKey) $("opt-wave-path").click();
  if ((e.key === "m" || e.key === "M") && !e.ctrlKey && !e.altKey) addMarker(st.cursor);
  // G: the selected rows into a new group (Ctrl+G is Go to line). The key is not also typed
  // into the name box the dialog opens with.
  if ((e.key === "g" || e.key === "G") && !e.ctrlKey && !e.altKey && st.selectedRows.size) { e.preventDefault(); groupTracks(selectedTracks()); }
  if (e.altKey) return; // Alt+arrows: back and forward in the source
  if (e.key === "ArrowRight") $("edge-next").click();
  if (e.key === "ArrowLeft") $("edge-prev").click();
});

// ---------- drag and drop between RTL and waveform ----------
// Pointer-based (not HTML5 DnD): WebKitGTK starts a text selection instead of a drag on some
// elements, so drags are tracked by hand and dropped on the zone under the pointer.
// A payload is {kind: "signal" | "wave", signal, label}; zones accept one kind.
const zones = []; // {el, kind, onDrop}
function dropZone(el, kind, onDrop) { zones.push({ el, kind, onDrop }); }
let drag = null; // {payload, x, y, ghost, started}

function startDrag(e, payload) {
  if (e.button !== 0) return;
  e.preventDefault(); // no text selection while dragging
  drag = { payload, x: e.clientX, y: e.clientY, ghost: null, started: false };
}
function zoneAt(x, y) {
  const el = document.elementFromPoint(x, y);
  return zones.find((z) => z.kind === drag.payload.kind && z.el.contains(el));
}
document.addEventListener("mousemove", (e) => {
  if (!drag) return;
  if (!drag.started) {
    if (Math.hypot(e.clientX - drag.x, e.clientY - drag.y) < 5) return;
    drag.started = true;
    drag.ghost = Object.assign(document.createElement("div"), { className: "drag-ghost", textContent: drag.payload.label });
    document.body.appendChild(drag.ghost);
    window.getSelection()?.removeAllRanges();
  }
  e.preventDefault();
  drag.ghost.style.left = `${e.clientX + 12}px`;
  drag.ghost.style.top = `${e.clientY + 8}px`;
  // Rows dragged within the names column are moved there.
  drag.slot = drag.payload.tracks ? rowSlot(e.clientX, e.clientY, drag.payload) : null;
  showRowDrop(drag.slot);
  const z = drag.slot ? null : zoneAt(e.clientX, e.clientY);
  for (const zz of zones) zz.el.classList.toggle("drop-hover", zz === z);
});
document.addEventListener("mouseup", (e) => {
  if (!drag) return;
  const d = drag;
  drag = null;
  if (!d.started) return;
  d.ghost.remove();
  for (const z of zones) z.el.classList.remove("drop-hover");
  showRowDrop(null);
  if (d.slot) moveTracks(d.payload.tracks, d.slot.anchor, d.slot.group);
  else { drag = d; const z = zoneAt(e.clientX, e.clientY); drag = null; if (z) z.onDrop(d.payload); }
  suppressClick = true;
  setTimeout(() => (suppressClick = false), 0);
});
let suppressClick = false;
document.addEventListener("click", (e) => { if (suppressClick) { e.stopPropagation(); e.preventDefault(); } }, true);

dropZone($("wave-pane"), "signal", (p) => (p.scope != null ? addScopeSignals(p.scope) : addSignal(p.signal)));

/// The signals declared in a scope (not its parameters, nor those of Instances below it), read
/// together.
async function addScopeSignals(scope) {
  const kids = await call("children", { scope });
  // Not parameters, nor large arrays (which would ask for their elements).
  const ids = kids.signals.filter((g) => g.kind !== "parameter" && !(g.lazy_range && !g.bound)).map((g) => g.id);
  if (!ids.length) { status("No signals in this scope"); return; }
  await addSignals(ids);
}
for (const el of document.querySelectorAll(".drop-rtl")) dropZone(el, "wave", (p) => p.signal != null && jumpToSignal(p.signal));

// ---------- groups of rows ----------
// A group is {key, name, collapsed}, set on its rows (t.group); it exists while it has rows.
let nextGroupKey = 0;
const groupsOf = () => [...new Set(st.tracks.map((t) => t.group).filter(Boolean))];
const makeGroup = (name, collapsed = false) => ({ key: `g${++nextGroupKey}`, name, collapsed });
function newGroupName() {
  const used = new Set(groupsOf().map((g) => g.name));
  let k = 1;
  while (used.has(`G${k}`)) k++;
  return `G${k}`;
}
const selectedTracks = () => st.tracks.filter((_, i) => st.selectedRows.has(i));
function selectTracks(ts) {
  const want = new Set(ts);
  st.selectedRows = new Set(st.tracks.flatMap((t, i) => (want.has(t) ? [i] : [])));
}
/// Keeps each group's rows together, where the group's first row is.
function normalizeGroups() {
  const out = [], done = new Set();
  for (const t of st.tracks) {
    if (!t.group) { out.push(t); continue; }
    if (done.has(t.group)) continue;
    done.add(t.group);
    for (const u of st.tracks) if (u.group === t.group) out.push(u);
  }
  st.tracks = out;
}
// Enter takes the name (the form's first button is Cancel).
$("name-input").addEventListener("keydown", (e) => { if (e.key === "Enter") { e.preventDefault(); $("name-dialog").close("ok"); } });
/// Asks for a name; null when cancelled.
async function askName(title, value) {
  const dlg = $("name-dialog");
  $("name-title").textContent = title;
  $("name-input").value = value;
  dlg.returnValue = "";
  dlg.showModal();
  $("name-input").select();
  await new Promise((done) => dlg.addEventListener("close", done, { once: true }));
  const name = $("name-input").value.trim();
  return dlg.returnValue === "ok" && name ? name : null;
}
/// Puts `ts` in a new group, where the first of them is.
async function groupTracks(ts, name = null) {
  if (!ts.length) return null;
  name ??= await askName(`Group ${ts.length} row(s)`, newGroupName());
  if (!name) return null;
  remember();
  const g = makeGroup(name);
  for (const t of ts) t.group = g;
  normalizeGroups();
  selectTracks(ts);
  renderWaveRows();
  status(`Group ${name}: ${ts.length} rows`, false);
  return g;
}
function ungroup(g) {
  remember();
  for (const t of st.tracks) if (t.group === g) t.group = null;
  renderWaveRows();
  status(`Ungrouped ${g.name}`, false);
}
function ungroupTracks(ts) {
  remember();
  // Out of the group, below its other rows.
  const left = new Set(ts);
  const groups = new Set(ts.map((t) => t.group));
  const rest = st.tracks.filter((t) => !left.has(t));
  for (const g of groups) {
    const at = rest.findLastIndex((t) => t.group === g);
    const mine = ts.filter((t) => t.group === g);
    for (const t of mine) t.group = null;
    rest.splice(at + 1, 0, ...mine);
  }
  st.tracks = rest;
  selectTracks(ts);
  renderWaveRows();
}
async function renameGroup(g) {
  const name = await askName("Rename group", g.name);
  if (!name || name === g.name) return;
  remember();
  g.name = name;
  renderWaveRows();
}
function toggleGroup(g, open = g.collapsed) {
  g.collapsed = !open;
  renderWaveRows();
}
function removeGroup(g) {
  selectTracks(st.tracks.filter((t) => t.group === g));
  removeSelected();
}
/// Moves `ts` (kept in list order) before `anchor` (a track not among them; null: the end),
/// into `group` (null: no group).
function moveTracks(ts, anchor, group) {
  remember();
  const moving = new Set(ts);
  ts = st.tracks.filter((t) => moving.has(t));
  const rest = st.tracks.filter((t) => !moving.has(t));
  const at = anchor ? rest.indexOf(anchor) : -1;
  for (const t of ts) t.group = group;
  rest.splice(at < 0 ? rest.length : at, 0, ...ts);
  st.tracks = rest;
  normalizeGroups();
  selectTracks(ts);
  renderWaveRows();
  const whole = group && st.tracks.filter((t) => t.group === group).length === ts.length;
  status(whole ? `Moved group ${group.name}` : `Moved ${ts.length} row(s)` + (group ? ` into ${group.name}` : ""), false);
}
/// Where rows dragged to (x, y) go, when that is over the names column: {top, into, anchor, group}.
/// On the middle of a group's header they go into it, at its end; between rows they go there,
/// into the group of the row below (or above, at a group's end); below all rows, to the end.
function rowSlot(x, y, payload) {
  const names = $("wave-names").getBoundingClientRect(), body = $("wave-body").getBoundingClientRect();
  if (x < names.left || x > names.right || y < body.top || y > body.bottom) return null;
  // Near the top or bottom edge the list scrolls.
  const wb = $("wave-body");
  if (y < body.top + 16) wb.scrollTop -= ROW_H; else if (y > body.bottom - 16) wb.scrollTop += ROW_H;
  const rows = shownRows, moving = new Set(payload.tracks), whole = payload.group ?? null;
  const yy = y - $("wave-names").getBoundingClientRect().top;
  // The first track at or after row k that does not move.
  const trackFrom = (k) => {
    for (; k < rows.length; k++) {
      const r = rows[k];
      if (r.head) { const m = st.tracks.find((t) => t.group === r.head && !moving.has(t)); if (m) return m; continue; }
      if (!r.field && !moving.has(r.t)) return r.t;
    }
    return null;
  };
  const after = (g) => { // the first track after group g that does not move
    const last = st.tracks.findLastIndex((t) => t.group === g);
    return st.tracks.slice(last + 1).find((t) => !moving.has(t)) ?? null;
  };
  const i = Math.floor(yy / ROW_H), r = rows[i], f = yy / ROW_H - i;
  if (r?.head && !whole && f > 0.25 && f < 0.75) return { top: i * ROW_H, into: true, anchor: after(r.head), group: r.head };
  if (yy >= rows.length * ROW_H) return { top: rows.length * ROW_H, anchor: null, group: null };
  let k = Math.max(0, Math.round(yy / ROW_H));
  while (rows[k]?.field) k++;
  const below = rows[k], above = rows[k - 1];
  let group = null;
  if (below && !below.head) group = below.t.group;
  else if (above && !above.head) group = above.t.group;
  else if (above?.head && !above.head.collapsed) group = above.head;
  // A group stays out of other groups: before the one it is dropped in.
  if (whole && group && group !== whole) {
    const h = rows.findIndex((x) => x.head === group);
    return { top: h * ROW_H, anchor: trackFrom(h), group: whole };
  }
  if (whole) group = whole;
  return { top: k * ROW_H, anchor: trackFrom(k), group };
}
function showRowDrop(slot) {
  let el = $("row-drop");
  if (!slot) { el?.remove(); return; }
  if (!el) { el = Object.assign(document.createElement("div"), { id: "row-drop" }); $("wave-body").appendChild(el); }
  el.className = slot.into ? "into" : "";
  el.style.top = `${slot.top}px`;
}

// ---------- Trace Driver / Trace Load ----------
async function runTrace(signalId, role) {
  const row = await call("signal_row", { signal: signalId });
  const hits = await call("trace", { signal: signalId, role });
  const what = role === "driver" ? "Drivers" : "Loads";
  $("trace-title").textContent = `${what} of ${row?.path ?? signalId}  (${hits.length})`;
  const list = $("trace-list");
  list.innerHTML = "";
  if (!hits.length) list.innerHTML = `<div class="hit" style="color:var(--dim)">No ${what.toLowerCase()} found${role === "driver" ? " (driven only from outside the indexed design?)" : ""}.</div>`;
  hits.forEach((h, i) => {
    const el = document.createElement("div");
    el.className = "hit";
    const file = h.loc.file.split("/").pop();
    const vif = h.kind === "vif";
    if (vif) {
      el.classList.add("vif");
      el.title = `Through a virtual interface handle: possible for every Instance of the interface (the handle is bound at run time). ${h.path}`;
    }
    el.innerHTML = `<span class="k">${vif ? "virtual if" : esc(h.kind)}</span><span class="at" title="${esc(h.loc.file)}">${esc(file)}:${h.loc.line}</span>` +
      `<span class="tx">${esc(h.text)}</span>` +
      (h.via.length ? `<span class="via" title="ports crossed">⇄${h.via.length}</span>` : "") +
      `<span class="pth">${esc(h.path)}</span>`;
    const vias = document.createElement("div");
    vias.className = "vias";
    vias.hidden = true;
    for (const v of h.via) {
      const d = document.createElement("div");
      d.textContent = `via port ${v.path}` + (v.loc ? `  (${v.loc.file.split("/").pop()}:${v.loc.line})` : "");
      d.onclick = (e) => { e.stopPropagation(); if (v.loc) jumpToSite(v.signal, v.loc.line); };
      vias.appendChild(d);
    }
    el.onclick = () => {
      list.querySelectorAll(".hit.active").forEach((x) => x.classList.remove("active"));
      el.classList.add("active");
      vias.hidden = !h.via.length ? true : !vias.hidden;
      if (vif) showFile(h.loc.file, h.loc.line, h.signal); else jumpToSite(h.signal, h.loc.line);
    };
    list.append(el, vias);
    if (hits.length === 1 && i === 0) el.click();
  });
  $("trace-panel").hidden = false;
  status(`${what}: ${hits.length}`);
}

/// Shows a source file outside any Instance (class code), read-only and without Annotations.
async function showFile(file, line, signalId) {
  navLeave();
  const text = await call("file_source", { file });
  st.source = { file, text, scope_path: file, instance: null, line };
  st.names = new Map();
  st.insts = new Map();
  st.macroUses = new Map();
  st.ann = new Map();
  await readMarks();
  $("source-title").textContent = `${file}  (class code; not traced)`;
  renderSource();
  scrollToLine(line);
  navPush();
  if (signalId != null) selectSignal(signalId, "rtl");
}

/// Shows a file the one shown includes: read in the same Instance, so its names and values stay.
async function showInclude(file, line = null) {
  navLeave();
  const text = await call("file_source", { file });
  st.source = { ...st.source, file, text, line, included: true };
  st.macroUses = new Map();
  await readMarks();
  $("source-title").textContent = `${st.source.scope_path}  —  included file  (${file})`;
  renderSource();
  if (line) scrollToLine(line); else $("source").scrollTop = 0;
  navPush();
}

/// Shows the source line of a site, in the Instance of the Signal named there.
async function jumpToSite(signalId, line) {
  const t = await call("signal_target", { signal: signalId });
  if (!t) return;
  const scope = await revealScope(t.scope_path);
  if (scope != null) await markScope(scope);
  await showSource(t.scope, line);
  selectSignal(signalId, "rtl");
}
$("trace-close").onclick = () => ($("trace-panel").hidden = true);

// ---------- Active Driver ----------
// Which driver made the selected Signal's value at the Cursor: the Cursor goes to that change,
// and the driver whose right-hand side gives the new value is shown (one: gone to; several, or
// none that could be told: listed in Messages).
const VERDICT = { matches: "✔ gives it", unknown: "? can't tell", differs: "✘ other value" };
async function activeDriver(signalId, time = st.cursor) {
  const r = await call("active_driver", { signal: signalId, time: Math.round(time), radix: st.radix });
  if (r.time == null) {
    logMsg(`Active Driver of ${r.path}: no value in the Waveform File (Unbound)`, { level: "warn", show: true });
    return;
  }
  if (r.time !== st.cursor) { await setCursor(r.time); revealCursor(); }
  const goTo = (c) => (c.kind === "vif" ? showFile(c.loc.file, c.loc.line, c.signal) : jumpToSite(c.signal, c.loc.line));
  const matches = r.candidates.filter((c) => c.verdict === "matches");
  const pick = matches.length === 1 ? matches[0] : r.candidates.length === 1 ? r.candidates[0] : null;
  const head = `Active Driver of ${r.path} = ${r.value} (changed at ${fmtTime(r.time)})`;
  const where = (c) => `${basename(c.loc.file)}:${c.loc.line}`;
  const text = !r.candidates.length ? `${head}: no driver found (driven only from outside the indexed design?)`
    : pick ? `${head}: ${where(pick)}  ${pick.text}`
    : matches.length ? `${head}: ${matches.length} drivers give this value; listed`
    : `${head}: no driver could be told to give it; all listed`;
  const items = r.candidates.map((c) => ({
    kind: VERDICT[c.verdict], label: `${where(c)}  ${c.text}`,
    // The right-hand side's value, unless it is a constant that reads the same.
    detail: c.rhs_text == null ? "" : c.rhs?.replace(/^.*::/, "").toLowerCase() === c.rhs_text.toLowerCase() ? ""
      : `${c.rhs} = ${c.rhs_text}${c.at != null && c.at !== r.time ? " (before the change)" : ""}`,
    title: `${c.path}${c.via.length ? ` (via ${c.via.length} port${c.via.length > 1 ? "s" : ""})` : ""}`,
    act: () => goTo(c),
  }));
  logMsg(text, { level: pick || !r.candidates.length ? "result" : "warn", items, show: !pick });
  status(text, false);
  if (pick) await goTo(pick);
}
$("wave-canvas").addEventListener("dblclick", (e) => {
  // A double-click on a row: the Active Driver of its signal at that time.
  const row = Math.floor((e.offsetY + $("wave-body").scrollTop) / ROW_H);
  const r = visibleRows()[row];
  if (isTrack(r)) activeDriver(r.t.row.id, snapTime(tOf(e.offsetX, e.currentTarget.clientWidth), r));
});

// ---------- Alias: names for values ----------
let aliasFor = null;
const aliasLines = (names) => names.map(([v, n]) => `${v} ${n}`).join("\n");
/// The Alias dialog of a signal; it applies to the selected rows when the signal's is one of them.
async function aliasDialog(signalId) {
  const a = await call("alias_get", { signal: signalId });
  const sel = [...st.selectedRows].map((i) => st.tracks[i]?.row.id).filter((id) => id != null);
  aliasFor = { ids: sel.includes(signalId) ? [...new Set(sel)] : [signalId], source: a.source, path: a.path };
  const more = aliasFor.ids.length > 1 ? ` and ${aliasFor.ids.length - 1} more selected` : "";
  $("alias-title").textContent = `Alias of ${a.path}${more}`;
  $("alias-text").value = aliasLines(a.names);
  $("alias-msg").textContent = a.names.length ? "" : a.source.length ? `The source offers ${a.source.length} names: From source.` : "";
  $("alias-dialog").returnValue = "";
  $("alias-dialog").showModal();
}
$("alias-source").onclick = () => {
  const src = aliasFor?.source ?? [];
  $("alias-text").value = aliasLines(src);
  $("alias-msg").textContent = src.length ? `${src.length} names from the parameters in the source.` : "No parameters are assigned to it or listed by its case statements.";
};
$("alias-clear").onclick = () => { $("alias-text").value = ""; $("alias-msg").textContent = ""; };
$("alias-load").onclick = async () => {
  const cwd = st.lastReq?.cwd;
  const p = await pickPath("file", "Alias file", cwd ? cwd + "/" : null);
  if (!p) return;
  try {
    const names = await invoke("alias_read_file", { path: p });
    $("alias-text").value = aliasLines(names);
    $("alias-msg").textContent = `${names.length} names from ${basename(p)}.`;
  } catch (e) { $("alias-msg").textContent = String(e); }
};
$("alias-save").onclick = async () => {
  let names;
  try { names = await invoke("alias_parse", { text: $("alias-text").value }); } catch (e) { $("alias-msg").textContent = String(e); return; }
  const cwd = st.lastReq?.cwd ?? "";
  const leaf = (aliasFor?.path ?? "signal").split(".").pop();
  const p = await pickPath("save", "Save alias file", cwd, [{ name: "Alias files (*.alias)", extensions: ["alias"] }], `${leaf}.alias`);
  if (!p) return;
  try { await invoke("alias_write_file", { path: p, names }); $("alias-msg").textContent = `Saved to ${basename(p)}.`; } catch (e) { $("alias-msg").textContent = String(e); }
};
// Apply checks the text first: the dialog stays open on a mistake.
$("alias-ok").onclick = async (e) => {
  e.preventDefault();
  let names;
  try { names = await invoke("alias_parse", { text: $("alias-text").value }); } catch (err) { $("alias-msg").textContent = String(err); return; }
  $("alias-dialog").close("ok");
  await setAlias(aliasFor.ids, names);
};
/// Sets the alias of `ids` (kept in the session) and shows their rows with it.
async function setAlias(ids, names) {
  await call("alias_set", { signals: ids, names });
  for (const id of ids) st.aliases.set(id, names);
  const rows = st.tracks.filter((t) => ids.includes(t.row.id));
  for (const t of rows) t.loading = { id: null, progress: 0 };
  renderWaveRows();
  if (rows.length) await fetchTracks(rows);
  await refreshValues();
  renderWaveRows();
  if (st.sync.cursor) refreshAnnotations();
  status(names.length ? `Alias of ${names.length} values set for ${ids.length} signal(s)` : `Alias removed from ${ids.length} signal(s)`);
}

// ---------- context menu ----------
/// `track`: the waveform row clicked, when the menu is one's.
function contextMenu(e, signalId, track = null, extra = []) {
  const fromWave = !!track;
  e.preventDefault();
  // A right-click on one of the selected rows keeps them selected (the menu acts on them all).
  if (fromWave && !selectedTracks().includes(track)) selectTracks([track]);
  selectSignal(signalId, fromWave ? "wave" : "rtl", !fromWave);
  if (fromWave) renderWaveRows();
  const items = [
    ["Trace Driver", "D", () => runTrace(signalId, "driver")],
    ["Trace Load", "L", () => runTrace(signalId, "load")],
    ["Active Driver", "A", () => activeDriver(signalId)],
    ["Alias…", "", () => aliasDialog(signalId)],
    fromWave ? ["Go to declaration", opens(track) ? "" : "dbl-click", () => jumpToSignal(signalId)] : ["Add to waveform", "dbl-click", () => addSignal(signalId)],
  ];
  if (fromWave) {
    const t = track;
    if (opens(t)) items.push([t.expanded ? "Collapse" : "Expand", "dbl-click", () => toggleRow(t)]);
    items.push(["Copy value", "", () => copyText(t?.value ?? "", "value")], ["Copy name", "", () => copyText(t?.row.path ?? "", "name")],
      ["Copy name = value", "Ctrl+C", () => copyRows()]);
  }
  items.push(...extra);
  showMenu(e, items);
}
/// A menu of `[label, key, action]` at the pointer.
function showMenu(e, items) {
  e.preventDefault();
  const m = $("ctx-menu");
  m.innerHTML = "";
  for (const [label, key, fn] of items) {
    const d = document.createElement("div");
    d.innerHTML = `<span>${label}</span><span class="key">${key}</span>`;
    d.onmousedown = (ev) => { ev.stopPropagation(); m.hidden = true; fn(); };
    m.appendChild(d);
  }
  m.hidden = false;
  placeInWindow(m, e.clientX, e.clientY);
}
/// Keeps a menu opened at (x, y) inside the window: one that would run past the bottom opens
/// upward from the pointer (or sits at the bottom edge), past the right edge to the left; one
/// taller than the window scrolls.
function placeInWindow(m, x, y) {
  // Its size measured where it has the whole window: near an edge it would shrink to the room left.
  m.style.left = "0px"; m.style.top = "0px";
  const pad = 4, w = m.offsetWidth, h = m.offsetHeight;
  m.style.left = `${x + w <= innerWidth - pad ? x : Math.max(pad, x - w >= pad ? x - w : innerWidth - w - pad)}px`;
  m.style.top = `${y + h <= innerHeight - pad ? y : Math.max(pad, y - h >= pad ? y - h : innerHeight - h - pad)}px`;
}
document.addEventListener("mousedown", () => ($("ctx-menu").hidden = true));
$("source").addEventListener("contextmenu", (e) => {
  const sid = e.target.dataset?.signal;
  if (sid) contextMenu(e, Number(sid));
  else e.preventDefault();
});
$("signals").addEventListener("contextmenu", (e) => {
  const row = e.target.closest(".sigrow");
  if (row?.dataset.signal) contextMenu(e, Number(row.dataset.signal));
});
$("wave-names").addEventListener("contextmenu", (e) => {
  const i = Number(e.target.closest(".row")?.dataset.i ?? -1);
  const r = visibleRows()[i];
  if (r?.head) {
    const g = r.head;
    showMenu(e, [
      ["Rename group…", "dbl-click", () => renameGroup(g)],
      [g.collapsed ? "Expand" : "Collapse", "", () => toggleGroup(g)],
      ["Ungroup", "", () => ungroup(g)],
      ["Remove group and its rows", "", () => removeGroup(g)],
    ]);
    return;
  }
  if (!isTrack(r)) return;
  // The selected rows when this one is among them, else this one.
  const ts = st.selectedRows.has(r.ti) ? selectedTracks() : [r.t];
  const extra = [["Group rows…", "G", () => groupTracks(ts)]];
  if (ts.some((t) => t.group)) extra.push(["Remove from group", "", () => ungroupTracks(ts.filter((t) => t.group))]);
  contextMenu(e, r.t.row.id, r.t, extra);
});
document.addEventListener("keydown", (e) => {
  if (e.target.tagName === "INPUT" || st.selected == null || e.ctrlKey || e.altKey) return;
  if (e.key === "d" || e.key === "D") runTrace(st.selected, "driver");
  if (e.key === "l" || e.key === "L") runTrace(st.selected, "load");
  if (e.key === "a" || e.key === "A") activeDriver(st.selected);
});

// ---------- toolbar ----------
for (const k of ["cursor", "selection", "scope"]) {
  $(`sync-${k}`).onchange = (e) => {
    st.sync[k] = e.target.checked;
    if (k === "cursor" && e.target.checked) refreshAnnotations();
  };
}
$("radix").onchange = async (e) => { st.radix = e.target.value; await refetchTracks(); refreshAnnotations(); };
$("btn-open").onclick = () => {
  const f = $("open-dialog").querySelector("form");
  // Start from what is open now.
  for (const n of ["cwd", "filelist", "top", "wave"]) f[n].value ||= st.lastReq?.[n] ?? "";
  $("open-dialog").showModal();
  updateTopCandidates();
};

// ---------- choosing files ----------
const dirname = (p) => (p.includes("/") ? p.slice(0, p.lastIndexOf("/")) || "/" : "");
const basename = (p) => p.slice(p.lastIndexOf("/") + 1);
/// `p` as written in a field relative to `dir` (absolute stays absolute).
const absolute = (p, dir) => (!p || p.startsWith("/") || !dir ? p : `${dir.replace(/\/$/, "")}/${p}`);
/// `p` relative to `dir` when it lies inside it, else as is.
const relative = (p, dir) => (dir && p.startsWith(dir.replace(/\/$/, "") + "/") ? p.slice(dir.replace(/\/$/, "").length + 1) : p);
/// Asks for a path with the system's chooser; null when cancelled. `near`: a path to start at.
async function pickPath(kind, title, near, filters = [], name = null) {
  const dir = near ? (kind === "dir" ? near : dirname(near) || near) : st.lastReq?.cwd;
  return call("pick_path", { kind, title, dir: dir || null, name, filters });
}
const SV_FILELIST = [{ name: "Filelists (*.f)", extensions: ["f", "F", "vc", "lst"] }, { name: "All files", extensions: ["*"] }];
const WAVES = [{ name: "Waveform Files (*.fst, *.vcd)", extensions: ["fst", "vcd"] }, { name: "All files", extensions: ["*"] }];

$("open-dialog").querySelectorAll("[data-pick]").forEach((b) => (b.onclick = async () => {
  const f = $("open-dialog").querySelector("form");
  const cwd = f.cwd.value.trim();
  const which = b.dataset.pick;
  if (which === "cwd") {
    const p = await pickPath("dir", "Working directory", cwd || null);
    if (!p) return;
    // Paths already given keep pointing at the same files.
    for (const n of ["filelist", "wave"]) if (f[n].value.trim()) f[n].value = relative(absolute(f[n].value.trim(), cwd), p);
    f.cwd.value = p;
  } else {
    const isList = which === "filelist";
    const cur = absolute(f[which].value.trim(), cwd);
    // An empty field starts in the working dir itself (the trailing / marks it a directory).
    const p = await pickPath("file", isList ? "Filelist" : "Waveform File", cur || (cwd ? cwd.replace(/\/$/, "") + "/" : null), isList ? SV_FILELIST : WAVES);
    if (!p) return;
    // No working directory yet: the Filelist's own, where a simulator is usually run from.
    if (!cwd && isList) f.cwd.value = dirname(p);
    f[which].value = relative(p, f.cwd.value.trim());
  }
  updateTopCandidates();
}));
$("open-dialog").querySelector("form").filelist.addEventListener("change", () => updateTopCandidates());
$("open-dialog").querySelector("form").cwd.addEventListener("change", () => updateTopCandidates());

/// Fills the Top field's choices with the Filelist's modules, likely Tops first; the only likely
/// Top fills an empty field.
async function updateTopCandidates() {
  const f = $("open-dialog").querySelector("form");
  const [cwd, filelist] = [f.cwd.value.trim(), f.filelist.value.trim()];
  const list = $("top-candidates");
  if (!cwd || !filelist) { list.innerHTML = ""; return; }
  const m = await invoke("filelist_modules", { cwd, filelist }).catch(() => ({ tops: [], others: [] }));
  list.innerHTML = [...m.tops.map((t) => [t, "likely Top"]), ...m.others.map((t) => [t, ""])]
    .map(([t, label]) => `<option value="${esc(t)}">${label}</option>`).join("");
  if (!f.top.value.trim() && m.tops.length === 1) f.top.value = m.tops[0];
}
$("open-dialog").addEventListener("close", async () => {
  if ($("open-dialog").returnValue !== "ok") return;
  const f = $("open-dialog").querySelector("form");
  const v = (n) => f[n].value.trim() || null;
  st.lastReq = { cwd: v("cwd") ?? ".", filelist: v("filelist"), top: v("top"), wave: v("wave"), rules: [] };
  st.tracks = []; st.selectedRows.clear(); st.markers = []; st.aliases.clear();
  undoStack.length = redoStack.length = 0;
  await openDesign(st.lastReq);
});
$("btn-reindex").onclick = () => reload("Reloaded", true);
$("btn-reload").onclick = () => reload("Reloaded");
$("btn-load-wave").onclick = () => loadWave();

/// Loads a Waveform File (asked for when `path` is not given) into the open design: the rows
/// shown are read from it, the Cursor and view kept within it.
async function loadWave(path = null) {
  const req = st.lastReq;
  if (!req || !st.info) { status("Open a design first"); return; }
  const cwd = req.cwd;
  path ??= await pickPath("file", "Load Waveform File", req.wave ? absolute(req.wave, cwd) : cwd ? `${cwd.replace(/\/$/, "")}/` : null, WAVES);
  if (!path) return;
  const rel = relative(path, cwd);
  let info;
  try { info = await call("load_wave", { path: rel }); } catch { return; } // the error is on the status line
  st.info = info;
  req.wave = rel;
  showRequest(req);
  loadedStamp = seenStamp = null;
  st.view = { t0: 0, t1: Math.max(1, info.end_time) };
  st.cursor = Math.min(st.cursor, info.end_time);
  // The Session is new: the aliases set by hand go to it again.
  for (const [id, names] of st.aliases) await call("alias_set", { signals: [id], names });
  for (const t of st.tracks) { t.row = (await call("signal_row", { signal: t.row.id })) ?? t.row; t.kids = null; t.loading = { id: null, progress: 0 }; }
  renderWaveRows();
  await refetchTracks();
  await refreshAnnotations();
  status(`Loaded ${basename(path)}: end time ${fmtTime(info.end_time)}` + (info.auto_rules.length ? `; binding root offset ${info.auto_rules.map((r) => r.wave_scope + "→" + r.design_scope).join(", ")}` : ""));
}
$("btn-editor").onclick = () => {
  if (!st.source?.file) return;
  const hl = $("source").querySelector(".ln.hl");
  call("open_external", { file: st.source.file, line: Number(hl?.dataset.line ?? st.source.line ?? 1), editor: cfg.editor });
};
/// The editor to open files in: `cmd` with {file} and {line}; null for the default.
function setEditor(cmd) {
  cfg.editor = cmd;
  saveSettings({ editor: cmd });
  status(cmd ? `Editor: ${cmd}` : "Editor: the default");
}
$("btn-editor-pick").onclick = async (e) => {
  const at = e.currentTarget.getBoundingClientRect();
  const list = await invoke("editor_list");
  const check = (on) => (on ? "✓" : "");
  const items = list.installed.map(([name, cmd]) => [esc(name), check(cfg.editor === cmd), () => setEditor(cmd)]);
  items.unshift([`Default <span class="key">${esc(list.default)}</span>`, check(!cfg.editor), () => setEditor(null)]);
  const custom = cfg.editor && !list.installed.some(([, c]) => c === cfg.editor);
  items.push([custom ? `Other… <span class="key">${esc(cfg.editor)}</span>` : "Other…", check(custom), async () => {
    const cmd = await askName("Editor command: {file} and {line} stand for the file and line", cfg.editor || list.default);
    if (!cmd) return;
    setEditor(cmd.includes("{file}") ? cmd : `${cmd} {file}`);
  }]);
  showMenu({ preventDefault() {}, clientX: at.right, clientY: at.bottom + 2 }, items);
};
$("diag-link").onclick = async (e) => {
  e.preventDefault();
  const list = await call("diagnostics");
  $("diag-list").innerHTML = list.map((d) => `<div class="diag-${d.severity}">${esc(d.severity)}: ${d.loc ? esc(`${d.loc.file}:${d.loc.line}: `) : ""}${esc(d.message)}</div>`).join("");
  $("diag-dialog").showModal();
};
window.addEventListener("resize", () => { viewChanged(); updateNamesScroll(); });

function esc(s) { return String(s ?? "").replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]); }

// ---------- Session ----------
function sessionState() {
  return {
    radix: st.radix, cursor: st.cursor, markers: st.markers, view: st.view, sync: st.sync,
    scope: treeNodes.get(st.scope)?.node.path ?? null,
    signals: st.tracks.map((t) => ({ path: t.row.path, expanded: t.expanded, ...(t.group ? { group: groupsOf().indexOf(t.group) } : {}) })),
    groups: groupsOf().map((g) => ({ name: g.name, collapsed: g.collapsed })),
    aliases: Object.fromEntries([...st.aliases].map(([id, names]) => [st.tracks.find((t) => t.row.id === id)?.row.path ?? null, names]).filter(([p]) => p)),
  };
}
$("btn-save").onclick = () => $("save-dialog").showModal();
$("save-browse").onclick = async () => {
  const cwd = st.lastReq?.cwd ?? "";
  const cur = absolute($("save-path").value.trim(), cwd);
  const p = await pickPath("save", "Save session as", cur || cwd, [{ name: "Sessions (*.muzio)", extensions: ["muzio"] }], basename(cur || "muzio_session.muzio"));
  // The chooser adds no extension: a name without one is a Session file.
  if (p) $("save-path").value = relative(/\.[^/]*$/.test(basename(p)) ? p : `${p}.muzio`, cwd);
};
$("save-dialog").addEventListener("close", async () => {
  if ($("save-dialog").returnValue !== "ok") return;
  const path = $("save-dialog").querySelector("form").path.value.trim();
  if (!path) return;
  await call("save_session", { path, state: sessionState() });
  status(`Session saved to ${path}`);
});

async function restoreSession(ui) {
  if (!ui) return;
  st.radix = ui.radix ?? st.radix;
  $("radix").value = st.radix;
  for (const k of ["cursor", "selection", "scope"]) if (ui.sync && k in ui.sync) { st.sync[k] = ui.sync[k]; $(`sync-${k}`).checked = ui.sync[k]; }
  if (ui.view) st.view = ui.view;
  st.markers = (ui.markers ?? []).slice().sort((a, b) => a - b);
  st.cursor = ui.cursor ?? 0;
  const missing = [];
  for (const [path, names] of Object.entries(ui.aliases ?? {})) {
    const id = await call("signal_by_path", { path });
    if (id == null) continue;
    await call("alias_set", { signals: [id], names });
    st.aliases.set(id, names);
  }
  const groups = (ui.groups ?? []).map((g) => makeGroup(g.name, !!g.collapsed));
  for (const s of ui.signals ?? []) {
    const id = await call("signal_by_path", { path: s.path });
    if (id == null) { missing.push(s.path); continue; }
    const [t] = await addSignals([id], { fetch: false });
    if (t && s.expanded) t.expanded = true;
    if (t && s.group != null) t.group = groups[s.group] ?? null;
  }
  normalizeGroups();
  if (ui.scope) { const id = await revealScope(ui.scope); if (id != null) await selectScope(id); }
  await refetchTracks();
  await refreshAnnotations();
  status(`Session restored` + (missing.length ? `; ${missing.length} signal(s) not in the design: ${missing.slice(0, 3).join(", ")}` : ""));
}

// ---------- signal lists: the waveform's rows, saved as an rc file ----------
// One line per row and group, in order:
//   addGroup [-collapsed] <name>  …  endGroup
//   addSignal [-expanded] <path in the design>
function signalsText() {
  const out = ["# muzio signal list: the rows of the waveform (File > Restore signals..., or muzio -rc <file>)"];
  let g = null;
  for (const t of st.tracks) {
    if (t.group !== g) {
      if (g) out.push("endGroup");
      g = t.group;
      if (g) out.push(`addGroup ${g.collapsed ? "-collapsed " : ""}${g.name}`);
    }
    out.push(`addSignal ${t.expanded ? "-expanded " : ""}${t.row.path}`);
  }
  if (g) out.push("endGroup");
  return out.join("\n") + "\n";
}
/// The rows of a signal list, [{path, expanded, group}]; null when the text is not one.
function parseSignals(text) {
  const rows = [];
  let group = null;
  for (const line of text.split("\n")) {
    const m = /^\s*(addSignal|addGroup|endGroup)\b\s*(?:(-expanded|-collapsed)\s+)?(.*?)\s*$/.exec(line);
    if (!m) continue;
    if (m[1] === "addSignal") { if (m[3]) rows.push({ path: m[3], expanded: m[2] === "-expanded", group }); }
    else group = m[1] === "addGroup" ? makeGroup(m[3] || newGroupName(), m[2] === "-collapsed") : null;
  }
  return rows.length ? rows : null;
}
const RC_FILES = [{ name: "Signal lists (*.rc)", extensions: ["rc"] }, { name: "All files", extensions: ["*"] }];
let signalsFile = null; // the list last saved or restored
async function saveSignals() {
  if (!st.tracks.length) { status("No signals in the waveform to save"); return; }
  const cwd = st.lastReq?.cwd ?? "";
  let p = await pickPath("save", "Save signals as", signalsFile ?? (cwd ? `${cwd.replace(/\/$/, "")}/` : null), RC_FILES, basename(signalsFile ?? "signal.rc"));
  if (!p) return;
  if (!/\.[^/]*$/.test(basename(p))) p += ".rc";
  await call("signals_write", { path: p, text: signalsText() });
  signalsFile = p;
  status(`${st.tracks.length} signal(s) saved to ${p}`);
}
/// Shows the rows of a signal list (asked for when `path` is not given) in place of the ones
/// shown. The signals present in the waveform are shown, whichever file it is; the others are
/// listed in Messages.
async function restoreSignals(path = null) {
  if (!st.info) { status("Open a design first"); return; }
  const cwd = st.lastReq?.cwd ?? "";
  path ??= await pickPath("file", "Restore signals", signalsFile ?? (cwd ? `${cwd.replace(/\/$/, "")}/` : null), RC_FILES);
  if (!path) return;
  let text;
  try { text = await call("signals_read", { path }); } catch { return; } // the error is on the status line
  const list = parseSignals(text);
  if (!list) { status(`${path}: no signals in it`); return; }
  const ids = await call("signals_by_path", { paths: list.map((r) => r.path) });
  const known = await call("signal_rows", { signals: ids.filter((id) => id != null) });
  const bound = new Map(known.filter(Boolean).map((r) => [r.id, r.bound || r.elements.length > 0]));
  // With no Waveform File loaded, those in the design.
  const there = (id) => id != null && (st.info.wave ? bound.get(id) : bound.has(id));
  const missing = list.filter((_, i) => !there(ids[i])).map((r) => r.path);
  if (missing.length) logMsg(`${basename(path)}: ${missing.length} signal(s) not in ${st.info.wave ? "the waveform" : "the design"}: ${missing.join(", ")}`, { level: "warn" });
  if (missing.length === list.length) { status(`${basename(path)}: none of its ${list.length} signals is in ${st.info.wave ? "the waveform" : "the design"}; the rows stay`); return; }
  remember();
  for (const t of st.tracks) if (t.loading) invoke("cancel_track", { key: t.key });
  st.tracks = []; st.selectedRows.clear();
  for (const [i, r] of list.entries()) {
    if (!there(ids[i])) continue;
    for (const t of await addSignals([ids[i]], { fetch: false })) { t.expanded = r.expanded && !!opens(t); t.group = r.group; }
  }
  signalsFile = absolute(path, cwd);
  await refetchTracks();
  status(`${basename(path)}: ${list.length - missing.length} signal(s) restored` + (missing.length ? `, ${missing.length} missing (see Messages)` : ""));
}
$("btn-save-signals").onclick = saveSignals;
$("btn-restore-signals").onclick = () => restoreSignals();

// ---------- Scope Binding Rules ----------
function ruleRow(r = { wave_scope: "", design_scope: "" }) {
  const tr = document.createElement("tr");
  tr.innerHTML = `<td><input class="w" list="wave-scopes" value="${esc(r.wave_scope)}" placeholder="blk_tb.u_blk" /></td><td><input class="d" list="design-scopes" value="${esc(r.design_scope)}" placeholder="tb.u_soc.u_blk" /></td><td><button type="button">✕</button></td>`;
  tr.querySelector("button").onclick = () => tr.remove();
  $("rules").querySelector("tbody").appendChild(tr);
}
$("btn-bindings").onclick = async () => {
  const [auto, user] = await call("binding_rules");
  $("auto-rules").textContent = auto.length ? `Detected root offset: ${auto.map((r) => `${r.wave_scope} → ${r.design_scope}`).join(", ")}` : "No root offset detected.";
  const hints = await call("binding_hints");
  $("wave-tops").textContent = `Waveform top scopes: ${hints.wave_tops.join(", ") || "none"}`;
  const fill = (id, list) => { $(id).innerHTML = list.slice(0, 5000).map((p) => `<option value="${esc(p)}">`).join(""); };
  fill("wave-scopes", hints.wave_scopes);
  fill("design-scopes", hints.design_scopes);
  $("rules").querySelector("tbody").innerHTML = "";
  user.forEach(ruleRow);
  $("bind-dialog").showModal();
};
$("rule-add").onclick = () => ruleRow();
$("rules-browse").onclick = async () => {
  const cwd = st.lastReq?.cwd;
  const p = await pickPath("file", "Scope Binding Rules file", absolute($("rules-file").value.trim(), cwd) || (cwd ? cwd + "/" : null));
  if (p) $("rules-file").value = relative(p, st.lastReq?.cwd ?? "");
};
$("rules-load").onclick = async () => {
  const path = $("rules-file").value.trim();
  if (!path) return;
  const rules = await call("load_rules_file", { path });
  rules.forEach(ruleRow);
};
$("bind-dialog").addEventListener("close", async () => {
  if ($("bind-dialog").returnValue !== "ok") return;
  const rules = [...$("rules").querySelectorAll("tbody tr")]
    .map((tr) => ({ wave_scope: tr.querySelector(".w").value.trim(), design_scope: tr.querySelector(".d").value.trim() }))
    .filter((r) => r.wave_scope && r.design_scope);
  const bound = await call("set_binding_rules", { rules });
  st.lastReq = { ...st.lastReq, rules };
  for (const t of st.tracks) { t.kids = null; t.row = (await call("signal_row", { signal: t.row.id })) ?? t.row; }
  await refetchTracks();
  await refreshAnnotations();
  if (st.scope != null) await selectScope(st.scope);
  status(`${rules.length} rule(s) applied; ${bound} design signals bound`);
});

// ---------- automatic reload when the simulation rewrites the Waveform File ----------
let loadedStamp = null, seenStamp = null, reloading = false;
/// Reloads the Waveform File and, when its sources changed (or `force`), the RTL: what is
/// shown stays shown.
async function reload(reason, force = false) {
  if (reloading) return;
  if (!st.info) { status("Open a design first"); return; }
  reloading = true;
  nav.off++;
  try {
    const oldEnd = st.info.end_time;
    // A view that showed the whole file keeps showing it as the simulation goes on.
    const whole = st.view.t0 <= 0 && st.view.t1 >= oldEnd;
    const stamp = JSON.stringify(await invoke("wave_stamp").catch(() => null));
    status("Reloading…", false);
    const paths = await pathsShown();
    let r;
    try { r = await call("reload", { force }); }
    catch { loadedStamp = stamp; return; } // keep the old data; try again when the file changes
    loadedStamp = stamp;
    st.info = r.info;
    showDesignState();
    if (whole) st.view = { t0: 0, t1: Math.max(1, st.info.end_time) };
    st.cursor = Math.min(st.cursor, st.info.end_time);
    let lost = [];
    if (r.reindexed) lost = await toNewIds(paths);
    // The Session is new: the aliases set by hand go to it again.
    for (const [id, names] of st.aliases) await call("alias_set", { signals: [id], names });
    const rows = await call("signal_rows", { signals: st.tracks.map((t) => t.row.id) });
    st.tracks.forEach((t, i) => { t.row = rows[i] ?? t.row; t.kids = null; });
    if (r.reindexed) await showAgain(paths);
    await refetchTracks();
    await refreshAnnotations();
    if (r.rtl_error) logMsg(`The RTL could not be reloaded: ${r.rtl_error}`, { level: "error" });
    if (lost.length) logMsg(`No longer in the design, taken off the waveform: ${lost.join(", ")}`, { level: "warn" });
    status(r.rtl_error ? `${reason}; the RTL was not (see Messages)` : `${reason}: ${st.info.wave ? "waveform" : ""}${st.info.wave && r.reindexed ? " and " : ""}${r.reindexed ? "RTL" : st.info.wave ? "" : "nothing changed"}`);
  } finally { nav.off--; reloading = false; }
}
/// What is shown, by path, before ids change.
async function pathsShown() {
  const ids = [...st.aliases.keys(), ...(st.selected == null ? [] : [st.selected])];
  const rows = await call("signal_rows", { signals: ids });
  return {
    path: new Map(ids.map((id, i) => [id, rows[i]?.path])),
    rows: selectedTracks(),
    open: [...treeNodes.values()].filter((t) => t.loaded && !t.childrenEl.hidden).map((t) => t.node.path).sort((a, b) => a.length - b.length),
    treeTop: $("tree").scrollTop,
    scope: treeNodes.get(st.scope)?.node.path ?? null,
    place: st.source?.file ? placeNow() : null,
  };
}
/// Rows, aliases and the selected Signal, to the ids their paths have now. Returns the paths of
/// rows no longer in the design, which go.
async function toNewIds(was) {
  const ids = await call("signals_by_path", { paths: st.tracks.map((t) => t.row.path) });
  const lost = st.tracks.filter((_, i) => ids[i] == null).map((t) => t.row.path);
  st.tracks.forEach((t, i) => { t.row = { ...t.row, id: ids[i] }; t.fields = t.kids = null; });
  st.tracks = st.tracks.filter((t) => t.row.id != null);
  selectTracks(was.rows);
  // The steps to undo hold rows with the old ids.
  undoStack.length = redoStack.length = 0;
  undoButtons();
  const old = [...was.path], now = await call("signals_by_path", { paths: old.map(([, p]) => p ?? "") });
  const to = new Map(old.map(([id], i) => [id, now[i]]));
  st.aliases = new Map([...st.aliases].map(([id, names]) => [to.get(id), names]).filter(([id]) => id != null));
  st.selected = to.get(st.selected) ?? null;
  st.modules = new Set(await call("module_names"));
  return lost;
}
/// The hierarchy and the source, as they were.
async function showAgain(was) {
  st.source = null; // its names are read again
  await renderTree(false);
  for (const p of was.open) { const id = await revealScope(p); if (id != null) await toggle(id, true); }
  const id = was.scope == null ? null : await revealScope(was.scope);
  if (id != null) await markScope(id); else { st.scope = null; renderSignals([], null); }
  $("tree").scrollTop = was.treeTop;
  const mark = st.scope;
  if (!was.place || !(await showPlace(was.place).catch(() => false))) { if (st.source == null) renderSource(); }
  // The source's scope may not be the one selected.
  if (mark != null && st.scope !== mark) await markScope(mark);
  $("tree").scrollTop = was.treeTop;
}
setInterval(async () => {
  if (!st.info?.wave || reloading) return;
  let stamp;
  try { stamp = JSON.stringify(await invoke("wave_stamp")); } catch { return; }
  if (loadedStamp === null) { loadedStamp = seenStamp = stamp; return; }
  // Reload once the file stopped changing for one poll (the simulator finished writing).
  if (stamp !== loadedStamp && stamp === seenStamp) await reload("The Waveform File changed on disk: reloaded");
  seenStamp = stamp;
}, 2000);

// ---------- settings: muzio.rc of the working directory ----------
// Pane sizes, pane fonts and source values, as `key = value` lines (see save_rc). Kept per
// working directory, read when a design from another directory is opened.
const LAYOUT = {
  // CSS variable: rc key, the element whose size it is, smallest size, largest size now.
  "--left-w": { key: "layout.left_width", el: "left", w: true, min: 180, max: () => innerWidth - 360 },
  "--tree-h": { key: "layout.hierarchy_height", el: "tree", min: 60,
    max: () => $("left").clientHeight - 60 - 2 * $("signals-title").offsetHeight - $("signals-filter").offsetHeight },
  "--wave-h": { key: "layout.wave_height", el: "wave-pane", min: 140,
    // What is left above keeps the left pane's titles and the signal filter, and some of the
    // hierarchy and the signal list.
    max: () => innerHeight - $("toolbar").offsetHeight - $("stale").offsetHeight - $("status").offsetHeight
      - Math.max(140, $("hier-title").offsetHeight + $("signals-title").offsetHeight + $("signals-filter").offsetHeight + 120) },
  "--trace-h": { key: "layout.trace_height", el: "trace-panel", min: 70, max: () => $("source-pane").clientHeight - 100 },
  "--names-w": { key: "layout.wave_names_width", el: "wave-head-names", w: true, min: 100,
    max: () => $("wave-pane").clientWidth - $("wave-head-values").offsetWidth - 200 },
  "--values-w": { key: "layout.wave_values_width", el: "wave-head-values", w: true, min: 60,
    max: () => $("wave-pane").clientWidth - $("wave-head-names").offsetWidth - 200 },
};
const FONT_PANES = ["hierarchy", "signals", "source"];
const cfg = { dir: null, path: "", layout: {}, fonts: {}, annotate: true, kinds: new Set(SIG_KINDS), snap: false, wavePath: true, editor: null };
const onOff = (v, dflt) => (v == null ? dflt : !/^(off|false|no|0)$/i.test(v));

/// Sizes a pane within its limits now; `cfg.layout` keeps what was asked, so a window made
/// smaller and then larger again gets it back.
function applySize(v, px) {
  const L = LAYOUT[v];
  const size = Math.round(Math.max(L.min, Math.min(Math.max(L.min, L.max()), px)));
  document.documentElement.style.setProperty(v, `${size}px`);
  if (v === "--trace-h") $("trace-panel").classList.add("sized");
  return size;
}
function resetSize(v) {
  delete cfg.layout[v];
  document.documentElement.style.removeProperty(v);
  if (v === "--trace-h") $("trace-panel").classList.remove("sized");
}
// The hierarchy last: its room depends on the bottom pane's height.
function applyLayout() {
  const vs = Object.keys(cfg.layout).sort((a, b) => (a === "--tree-h") - (b === "--tree-h"));
  for (const v of vs) applySize(v, cfg.layout[v]);
}
/// The hierarchy's height again within its limits, after the bottom pane changed the room.
function refitTree() { if (cfg.layout["--tree-h"]) applySize("--tree-h", cfg.layout["--tree-h"]); }

function applyFonts() {
  const root = document.documentElement.style;
  for (const p of FONT_PANES) {
    const f = cfg.fonts[p] || {};
    if (f.family) root.setProperty(`--font-${p}`, `"${f.family.replace(/"/g, "")}", "JetBrains Mono", "DejaVu Sans Mono", monospace`);
    else root.removeProperty(`--font-${p}`);
    if (f.size) root.setProperty(`--size-${p}`, `${f.size}px`); else root.removeProperty(`--size-${p}`);
  }
}
function applyAnnotate() {
  $("opt-annotate").checked = cfg.annotate;
  refreshAnnotations();
}

/// Reads `dir`'s muzio.rc and applies it (defaults for what it does not set).
async function loadSettings(dir) {
  const rc = await invoke("load_rc", { dir: dir ?? "" }).catch(() => ({ path: "", values: {} }));
  cfg.dir = dir ?? ""; cfg.path = rc.path;
  for (const v of Object.keys(LAYOUT)) resetSize(v);
  cfg.layout = {}; cfg.fonts = {};
  const val = rc.values;
  for (const [v, L] of Object.entries(LAYOUT)) { const n = parseInt(val[L.key]); if (n > 0) cfg.layout[v] = n; }
  for (const p of FONT_PANES) {
    const size = parseInt(val[`font.${p}.size`]);
    cfg.fonts[p] = { family: val[`font.${p}`] || "", size: size >= 6 && size <= 72 ? size : null };
  }
  cfg.annotate = onOff(val["source.values"], true);
  // signals.show: kinds listed (`all`, or some of input, output, inout, internal, parameter).
  // The older signals.parameters = off means all but parameters.
  const show = val["signals.show"];
  if (show != null) cfg.kinds = new Set(/^\s*all\s*$/i.test(show) ? SIG_KINDS : show.split(/[\s,]+/).filter((k) => SIG_KINDS.includes(k)));
  else cfg.kinds = new Set(SIG_KINDS.filter((k) => k !== "parameter" || onOff(val["signals.parameters"], true)));
  showKinds();
  renderSignals(shownSignals.signals, shownSignals.node);
  cfg.snap = onOff(val["wave.snap"], false);
  $("opt-snap").checked = cfg.snap;
  setWavePath(onOff(val["wave.hierarchy"], true));
  cfg.editor = val.editor || null;
  applyLayout(); applyFonts();
  if ($("opt-annotate").checked !== cfg.annotate) applyAnnotate();
  viewChanged();
}
/// Writes changed settings (`null` removes a key) to the working directory's muzio.rc.
async function saveSettings(values) {
  try { cfg.path = await invoke("save_rc", { dir: cfg.dir ?? "", values }); }
  catch (e) { status(`Settings not saved: ${e}`); }
}

// Dragging a pane border.
document.querySelectorAll(".splitter").forEach((h) => {
  const v = h.dataset.var, L = LAYOUT[v], horiz = h.classList.contains("col"), dir = Number(h.dataset.dir);
  h.addEventListener("mousedown", (e) => {
    if (e.button !== 0) return;
    e.preventDefault(); e.stopPropagation();
    const start = horiz ? e.clientX : e.clientY;
    const el = $(L.el), size0 = L.w ? el.offsetWidth : el.offsetHeight;
    let size = size0, frame = 0;
    h.classList.add("active");
    document.body.classList.add("resizing", horiz ? "resizing-col" : "resizing-row");
    const move = (ev) => {
      size = applySize(v, size0 + dir * ((horiz ? ev.clientX : ev.clientY) - start));
      if (v === "--wave-h") refitTree();
      cancelAnimationFrame(frame); frame = requestAnimationFrame(() => { drawWaves(); updateNamesScroll(); });
    };
    const up = () => {
      document.removeEventListener("mousemove", move);
      h.classList.remove("active");
      document.body.classList.remove("resizing", "resizing-col", "resizing-row");
      if (size === size0) return;
      cfg.layout[v] = size;
      saveSettings({ [L.key]: String(size) });
      viewChanged();
    };
    document.addEventListener("mousemove", move);
    document.addEventListener("mouseup", up, { once: true });
  });
  h.addEventListener("dblclick", (e) => {
    e.stopPropagation();
    resetSize(v);
    if (v === "--wave-h") refitTree();
    saveSettings({ [L.key]: null });
    viewChanged();
  });
});
window.addEventListener("resize", applyLayout);

// Signals pane: the kinds menu and the name filter.
/// The kinds menu's button and boxes, from cfg.kinds.
function showKinds() {
  const k = cfg.kinds;
  // Short, as the button shares the title with the scope: the kinds listed, or All less the
  // ones left out when that is shorter.
  const short = { input: "in", output: "out", inout: "inout", internal: "int", parameter: "param" };
  const shown = SIG_KINDS.filter((x) => k.has(x)), hidden = SIG_KINDS.filter((x) => !k.has(x));
  const label = k.size === SIG_KINDS.length ? "All"
    : k.size === 0 ? "None"
    : ["input", "output", "inout"].every((x) => k.has(x)) && k.size === 3 ? "Ports"
    : hidden.length < shown.length ? `All − ${hidden.map((x) => short[x]).join(", ")}`
    : shown.map((x) => short[x]).join(", ");
  $("sig-kinds").textContent = `${label} ▾`;
  $("sig-kinds").title = `Listed: ${shown.join(", ") || "nothing"}. Click to choose the kinds of signals to list.`;
  for (const b of $("sig-kinds-menu").querySelectorAll("input[data-kind]")) {
    b.checked = b.dataset.kind === "all" ? k.size === SIG_KINDS.length : k.has(b.dataset.kind);
  }
}
function setKinds(kinds) {
  cfg.kinds = new Set(kinds);
  showKinds();
  renderSignals(shownSignals.signals, shownSignals.node);
  const v = cfg.kinds.size === SIG_KINDS.length ? "all" : SIG_KINDS.filter((k) => cfg.kinds.has(k)).join(",");
  saveSettings({ "signals.show": v || "none", "signals.parameters": null });
}
$("sig-kinds").onclick = (e) => {
  const m = $("sig-kinds-menu");
  if (!m.hidden) { m.hidden = true; return; }
  const r = e.currentTarget.getBoundingClientRect();
  m.hidden = false;
  m.style.top = `${r.bottom + 2}px`;
  m.style.left = `${Math.max(4, r.right - m.offsetWidth)}px`;
  e.stopPropagation();
};
$("sig-kinds-menu").addEventListener("change", (e) => {
  const k = e.target.dataset.kind;
  if (k === "all") setKinds(e.target.checked ? SIG_KINDS : []);
  else setKinds(SIG_KINDS.filter((x) => (x === k ? e.target.checked : cfg.kinds.has(x))));
});
$("sig-kinds-menu").addEventListener("click", (e) => {
  if (e.target.dataset.preset) setKinds(e.target.dataset.preset.split(","));
});
$("sig-kinds-menu").addEventListener("mousedown", (e) => e.stopPropagation());
document.addEventListener("mousedown", () => ($("sig-kinds-menu").hidden = true));
document.addEventListener("keydown", (e) => { if (e.key === "Escape") $("sig-kinds-menu").hidden = true; });
$("sig-filter").addEventListener("input", () => renderSignals(shownSignals.signals, shownSignals.node));
$("sig-filter").addEventListener("keydown", (e) => { if (e.key === "Escape") { e.target.value = ""; renderSignals(shownSignals.signals, shownSignals.node); } });
$("opt-snap").onchange = (e) => {
  cfg.snap = e.target.checked;
  saveSettings({ "wave.snap": cfg.snap ? "on" : "off" });
};
function setWavePath(on) {
  cfg.wavePath = $("opt-wave-path").checked = on;
  renderWaveRows();
}
$("opt-wave-path").onchange = (e) => {
  setWavePath(e.target.checked);
  saveSettings({ "wave.hierarchy": cfg.wavePath ? "on" : "off" });
};
$("opt-annotate").onchange = (e) => {
  cfg.annotate = e.target.checked;
  saveSettings({ "source.values": cfg.annotate ? "on" : "off" });
  refreshAnnotations();
};

let fontsListed = false;
$("btn-settings").onclick = async () => {
  for (const tr of $("font-table").querySelectorAll("tbody tr")) {
    const f = cfg.fonts[tr.dataset.font] || {};
    tr.querySelector(".ff").value = f.family || "";
    tr.querySelector(".fs").value = f.size || "";
  }
  $("set-annotate").checked = cfg.annotate;
  $("rc-path").textContent = cfg.path || "muzio.rc";
  $("about").textContent = `muzio ${await invoke("app_version")}`;
  $("settings-dialog").showModal();
  if (!fontsListed) {
    fontsListed = true;
    const f = await invoke("font_families").catch(() => ({ monospace: [], other: [] }));
    $("font-list").innerHTML = [...f.monospace.map((n) => [n, "fixed width"]), ...f.other.map((n) => [n, ""])]
      .map(([n, l]) => `<option value="${esc(n)}">${l}</option>`).join("");
  }
};
$("layout-reset").onclick = () => {
  const values = {};
  for (const [v, L] of Object.entries(LAYOUT)) { resetSize(v); values[L.key] = null; }
  saveSettings(values);
  viewChanged();
};
$("settings-dialog").addEventListener("close", () => {
  if ($("settings-dialog").returnValue !== "ok") return;
  const values = {};
  for (const tr of $("font-table").querySelectorAll("tbody tr")) {
    const p = tr.dataset.font;
    const family = tr.querySelector(".ff").value.trim();
    const n = parseInt(tr.querySelector(".fs").value);
    const size = n >= 6 && n <= 72 ? n : null;
    cfg.fonts[p] = { family, size };
    values[`font.${p}`] = family || null;
    values[`font.${p}.size`] = size ? String(size) : null;
  }
  applyFonts();
  if ($("set-annotate").checked !== cfg.annotate) {
    cfg.annotate = $("set-annotate").checked;
    applyAnnotate();
  }
  values["source.values"] = cfg.annotate ? "on" : "off";
  saveSettings(values);
  drawWaves();
});

// ---------- start ----------
(async () => {
  const req = await invoke("startup_args");
  await loadSettings(req?.cwd ?? "");
  if (req) {
    st.lastReq = { ...req, session: null, signals: null };
    await openDesign(req);
    await restoreSession(req.session?.ui);
    if (req.signals) await restoreSignals(req.signals);
  } else status("Open a design: Open…  (or start with: muzio -f run.f -top tb_top -wave sim.fst  |  muzio -session x.muzio)");
  // A UI test (MUZIO_UI_TEST), run in this page's global scope.
  const uiTest = await invoke("ui_test_script").catch((e) => { console.error(e); return null; });
  // A test that does not parse ends the run with its error, rather than leaving it waiting.
  if (uiTest) try { (0, eval)(uiTest); } catch (e) { invoke("ui_test_report", { passed: 0, failed: 1, log: [`harness: ${e}`] }); }
})();
