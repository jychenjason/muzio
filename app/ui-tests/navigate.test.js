// dir: golden/basic
// args: -f run.f -top tb_top -wave sim.fst
// Messages, finding names in the design, Modules and Instances named in the source, and finding
// text in the source.

const msgs = () => qa("#msg-list .msg");
const lastMsg = () => msgs().at(-1);
const items = (m = lastMsg()) => qa(".msg-items .hit", m);
const label = (h) => q(".tx", h).textContent;
const node = (path) => qa("#tree .node").find((e) => e.title === path);
const selectedPath = () => q("#tree .node.selected")?.title;
const hlLine = () => q("#source .ln.hl");
/// Shows `path`'s own source: its Module's definition (a click in the hierarchy shows where an
/// Instance is instantiated instead).
async function open(path) {
  await until(() => node(path), `${path} in the tree`);
  await selectScope(await revealScope(path));
  await until(() => st.source?.scope_path === path && !st.source.at_instantiation && q("#source .ln"), `${path}'s source`);
}

test("Messages: the bottom pane's second tab logs the status line; a result counts as unread", async () => {
  await until(() => st.info && qa("#tree .node").length, "loaded");
  await until(() => msgs().some((m) => /^Loaded/.test(q(".text", m).textContent)), "Loaded logged");
  assert(q("#wave-pane").classList.contains("messages") && q('#bottom-tabs .tab[data-tab="messages"]').classList.contains("active"), "the Messages tab first");
  eq(q("#msg-unread").textContent, "", "nothing unread");
  // Adding a signal brings the waveform up.
  await addSignal(await invoke("signal_by_path", { path: "tb_top.clk" }));
  assert(!q("#wave-pane").classList.contains("messages") && q("#wave-body").offsetHeight > 0, "the Waveform tab once a row is added");
  st.tracks = []; renderWaveRows();
  logMsg("a result", { level: "result" });
  eq(q("#msg-unread").textContent, "1", "a result is unread");
  click(q('#bottom-tabs .tab[data-tab="messages"]'));
  assert(q("#wave-pane").classList.contains("messages") && q("#msg-view").offsetHeight > 0 && q("#wave-body").offsetHeight === 0, "Messages shown instead of the waves");
  eq(q("#msg-unread").textContent, "", "read");
  // The same message again is counted, not repeated.
  const n = msgs().length;
  status("twice"); status("twice");
  eq(msgs().length, n + 1, "one entry");
  eq(q(".times", lastMsg()).textContent, "×2", "counted");
  click(q('#bottom-tabs .tab[data-tab="wave"]'));
  assert(!q("#wave-pane").classList.contains("messages") && q("#wave-body").offsetHeight > 0, "waves back");
  click(q("#msg-clear"));
  eq(msgs().length, 0, "cleared");
});

test("find in the hierarchy: Instances and Signals of the whole design, listed in Messages", async () => {
  const f = q("#hier-find");
  f.value = "stage";
  key("Enter", f);
  await until(() => lastMsg() && /Find "stage": 4 scope\(s\), 0 signal\(s\)/.test(q(".text", lastMsg()).textContent), "4 scopes found");
  assert(q("#wave-pane").classList.contains("messages"), "Messages shown");
  eq(items().map(label).join(" "), "tb_top.u_dut.g_stage[0] tb_top.u_dut.g_stage[0].u_stage tb_top.u_dut.g_stage[1] tb_top.u_dut.g_stage[1].u_stage", "listed");
  click(items()[3]);
  await until(() => selectedPath() === "tb_top.u_dut.g_stage[1].u_stage", `selected (is ${selectedPath()})`);
  // A Signal: its declaration.
  f.value = "u_dut.r*";
  key("Enter", f);
  await until(() => /Find "u_dut.r\*": 0 scope\(s\), 2 signal\(s\)/.test(q(".text", lastMsg()).textContent), "u_dut.r*");
  const it = items().find((h) => label(h) === "tb_top.u_dut.result");
  assert(it, "result listed");
  click(it);
  await until(() => st.source?.scope_path === "tb_top.u_dut" && hlLine()?.textContent.includes("result") && st.selected === st.names.get("result"), "result's declaration, selected");
  // Exactly one: gone to at once.
  f.value = "last_pkt";
  key("Enter", f);
  // Logged, then gone to (the jump logs its own line after it).
  await until(() => msgs().some((m) => /Find "last_pkt": 0 scope\(s\), 1 signal\(s\)/.test(q(".text", m).textContent)) && Number(hlLine()?.dataset.line) === 12 && st.source.scope_path === "tb_top.u_dut", "last_pkt at once (dut.sv:12)");
  f.value = "nothing_like_this";
  key("Enter", f);
  await until(() => lastMsg().classList.contains("warn"), "nothing found: a warning");
  click(q('#bottom-tabs .tab[data-tab="wave"]'));
});

test("an Instance clicked in the hierarchy: its parent's source, at where it is instantiated", async () => {
  await until(() => node("tb_top"), "the tree");
  await revealScope("tb_top.u_dut.g_stage[1].u_stage");
  click(node("tb_top.u_dut"));
  await until(() => st.source?.scope_path === "tb_top.u_dut" && st.source.at_instantiation, "u_dut at its instantiation");
  eq(selectedPath(), "tb_top.u_dut", "u_dut selected in the hierarchy");
  eq(q("#signals-title").textContent.includes("tb_top.u_dut"), true, "its Signals listed");
  await until(() => hlLine()?.textContent.includes("u_dut ("), `tb_top's line of u_dut (${hlLine()?.textContent})`);
  assert(/instantiated in tb_top/.test(q("#source-title").textContent), q("#source-title").textContent);
  assert(q('#source .inst[data-inst="u_dut"]'), "tb_top's source, where u_dut is a link");
  // One made in a generate loop: in dut's source.
  click(node("tb_top.u_dut.g_stage[1].u_stage"));
  await until(() => st.source?.scope_path === "tb_top.u_dut.g_stage[1].u_stage" && Number(hlLine()?.dataset.line) === 17, "dut.sv:17");
  assert(/instantiated in dut/.test(q("#source-title").textContent), q("#source-title").textContent);
  // From there, a double-click on the Instance's name: its Module.
  const inst = q('#source .inst[data-inst="u_stage"]');
  const [x, y] = center(inst);
  mouse(inst, "dblclick", x, y, { detail: 2 });
  await until(() => st.source && !st.source.at_instantiation && st.source.module === "stage", "stage's definition");
  // The Top and a generate block: their own source, as before.
  click(node("tb_top"));
  await until(() => st.source?.scope_path === "tb_top" && !st.source.at_instantiation && st.source.module === "tb_top", "tb_top's own");
  click(node("tb_top.u_dut.g_stage[1]"));
  await until(() => st.source?.scope_path === "tb_top.u_dut.g_stage[1]" && Number(hlLine()?.dataset.line) === 16, "the generate block's line");
});

/// A plain double-click (the harness's dblclick also clicks first, which is what a hand does).
const msgWith = (re) => msgs().findLast((m) => re.test(q(".text", m).textContent));
const dbl = (el) => { const [x, y] = center(el); mouse(el, "dblclick", x, y, { detail: 2 }); };

test("a Module's name in the source, double-clicked: where it is instantiated (more: listed, the first shown)", async () => {
  await open("tb_top.u_dut");
  // `stage` in dut's source: two Instances (one per generate iteration).
  const stage = q('#source .mod[data-module="stage"]');
  assert(stage, "stage is a link");
  const nMsgs = msgs().length;
  click(stage);
  await sleep(100);
  eq(selectedPath(), "tb_top.u_dut", "a single click goes nowhere");
  eq(msgs().length, nMsgs, "nor lists anything");
  dblclick(q('#source .mod[data-module="stage"]')); // the source may have been drawn again
  const placed = await until(() => msgWith(/stage: instantiated in 2 places/), "two places");
  assert(q("#wave-pane").classList.contains("messages"), "listed in Messages");
  eq(items(placed).map(label).join(" "), "tb_top.u_dut.g_stage[0].u_stage tb_top.u_dut.g_stage[1].u_stage", "both");
  await until(() => selectedPath() === "tb_top.u_dut.g_stage[0]" && Number(hlLine()?.dataset.line) === 17, `the first at once: dut.sv:17 in g_stage[0] (is ${selectedPath()} line ${hlLine()?.dataset.line})`);
  assert(items(placed)[0].classList.contains("active"), "the first marked in the list");
  click(items(placed)[1]);
  await until(() => selectedPath() === "tb_top.u_dut.g_stage[1]" && Number(hlLine()?.dataset.line) === 17, `dut.sv:17 in g_stage[1] (is ${selectedPath()} line ${hlLine()?.dataset.line})`);
  // `dut` in dut's own header: instantiated once, in tb_top: there at once.
  dblclick(q('#source .mod[data-module="dut"]'));
  await until(() => selectedPath() === "tb_top" && hlLine()?.textContent.includes("u_dut ("), "tb_top's line of u_dut");
  // tb_top itself is the Top.
  dblclick(q('#source .mod[data-module="tb_top"]'));
  await until(() => /tb_top is a Top/.test(q(".text", lastMsg()).textContent) && lastMsg().classList.contains("warn"), "a Top");
  click(q('#bottom-tabs .tab[data-tab="wave"]'));
});

test("an Instance's name in the source, double-clicked: its Module's definition (a generate loop's: listed, the first opened)", async () => {
  await open("tb_top");
  click(q('#source .inst[data-inst="u_dut"]'));
  await sleep(100);
  eq(selectedPath(), "tb_top", "a single click goes nowhere");
  dbl(q('#source .inst[data-inst="u_dut"]'));
  await until(() => selectedPath() === "tb_top.u_dut" && st.source.scope_path === "tb_top.u_dut", "into u_dut");
  assert(/module\s+dut\b/.test(q("#source").innerText), "dut's definition shown");
  eq(window.getSelection().toString(), "", "the word is not left selected");
  dbl(q('#source .inst[data-inst="u_stage"]'));
  const two = await until(() => msgWith(/u_stage: 2 Instances/), "two u_stage");
  await until(() => selectedPath() === "tb_top.u_dut.g_stage[0].u_stage", "the first opened at once");
  assert(/module\s+stage\b/.test(q("#source").innerText), "stage's definition shown");
  click(items(two)[1]);
  await until(() => selectedPath() === "tb_top.u_dut.g_stage[1].u_stage", "g_stage[1].u_stage");
  click(q('#bottom-tabs .tab[data-tab="wave"]'));
});

test("find in the source: Ctrl+F, Enter / Shift+Enter, case, whole word, :line, Esc", async () => {
  await open("tb_top.u_dut");
  const inp = q("#find-input");
  const h0 = q("#source").offsetHeight;
  // The source fills the pane under its title (or the find bar), to the pane's bottom.
  const fills = (above) => {
    const r = q("#source").getBoundingClientRect(), pane = q("#source-pane").getBoundingClientRect();
    return Math.abs(r.bottom - pane.bottom) < 1 && Math.abs(r.top - above.getBoundingClientRect().bottom) < 1;
  };
  assert(fills(q("#source-pane > .pane-title")), "the source fills the pane");
  key("f", document.body, { ctrlKey: true });
  await until(() => !q("#find-bar").hidden && document.activeElement === inp, "the find bar, focused");
  assert(fills(q("#find-bar")), "the source under the find bar, to the bottom");
  const type = (v) => { inp.value = v; inp.dispatchEvent(new Event("input")); };
  const text = st.source.text;
  const count = (re) => (text.match(re) || []).length;
  type("clk");
  const n = count(/clk/gi);
  await until(() => q("#find-count").textContent === `1/${n}`, `1/${n} (is ${q("#find-count").textContent})`);
  // The values printed in the source are not searched: "00" is shown after `result`.
  type("rst_N");
  eq(q("#find-count").textContent, `1/${count(/rst_n/gi)}`, "case ignored");
  click(q("#find-case"));
  eq(q("#find-count").textContent, "no match", "match case");
  click(q("#find-case"));
  type("state");
  const all = count(/state/gi);
  click(q("#find-word"));
  const words = count(/\bstate\b/gi);
  assert(words < all, `whole words ${words} < ${all}`);
  eq(q("#find-count").textContent, `1/${words}`, "whole word");
  click(q("#find-word"));
  type("state");
  key("Enter", inp);
  eq(q("#find-count").textContent, `2/${all}`, "next");
  key("Enter", inp, { shiftKey: true });
  key("Enter", inp, { shiftKey: true });
  eq(q("#find-count").textContent, `${all}/${all}`, "previous wraps round");
  const cur = CSS.highlights.get("find-cur");
  assert(cur && cur.size === 1 && CSS.highlights.get("find").size === all, "highlighted");
  // A match across the colouring: `in_bus.pkt.data` (signal span, then plain text).
  type("in_bus.pkt.data");
  eq(q("#find-count").textContent, "1/1", "across elements");
  eq([...CSS.highlights.get("find-cur")][0].toString(), "in_bus.pkt.data", "the range's text");
  // :line
  type(":27");
  key("Enter", inp);
  await until(() => Number(hlLine()?.dataset.line) === 27, "line 27");
  key("Escape", inp);
  assert(q("#find-bar").hidden && CSS.highlights.get("find").size === 0 && CSS.highlights.get("find-cur").size === 0, "closed, no highlights");
  assert(fills(q("#source-pane > .pane-title")) && q("#source").offsetHeight === h0, "the room back");
  // Ctrl+G: its own box for the line; the text being found stays.
  inp.value = "clk";
  key("g", document.body, { ctrlKey: true });
  const go = q("#goto-input");
  await until(() => !q("#find-bar").hidden && document.activeElement === go, "Ctrl+G: the line box, focused");
  assert(!inp.offsetParent && q("#find-count").offsetParent == null, "the find box and its count hidden");
  eq(CSS.highlights.get("find").size, 0, "no find highlights while going to a line");
  go.value = "5";
  key("Enter", go);
  await until(() => Number(hlLine()?.dataset.line) === 5, "line 5");
  // Ctrl+F after Ctrl+G: the find box again, with its own text, not the line.
  key("f", document.body, { ctrlKey: true });
  await until(() => document.activeElement === inp && inp.offsetParent, "Ctrl+F: the find box");
  eq(inp.value, "clk", "the find text kept");
  assert(!go.offsetParent, "the line box hidden");
  key("Escape", inp);
});

test("Edit and View mark what is shown: Find or Go to line, the Waveform or Messages tab", async () => {
  const checked = (menu) => {
    mouse(qa("#menubar .menu-top").find((b) => b.textContent === menu), "mousedown", 0, 0);
    const r = qa("#menubar .menu-pop:not([hidden]) button.checked").map((b) => b.dataset.act);
    mouse(document.body, "mousedown", 0, 500);
    return r;
  };
  eq(checked("Edit"), [], "the bar closed: nothing");
  key("f", document.body, { ctrlKey: true });
  eq(checked("Edit"), ["find"]);
  key("g", document.body, { ctrlKey: true });
  eq(checked("Edit"), ["goto"]);
  key("Escape", q("#goto-input"));
  eq(checked("Edit"), [], "closed again");
  showTab("messages");
  eq(checked("View"), ["tab-messages"]);
  showTab("wave");
  eq(checked("View"), ["tab-wave"]);
  // Chosen from the menu: the check follows.
  mouse(qa("#menubar .menu-top").find((b) => b.textContent === "View"), "mousedown", 0, 0);
  click(q('[data-act="tab-messages"]'));
  await sleep(20);
  eq(checked("View"), ["tab-messages"], "after choosing Messages");
  showTab("wave");
});

test("find stays on a new source: matches found again", async () => {
  await open("tb_top.u_dut");
  key("f", document.body, { ctrlKey: true });
  const inp = q("#find-input");
  inp.value = "clk"; inp.dispatchEvent(new Event("input"));
  await open("tb_top");
  const n = (st.source.text.match(/clk/gi) || []).length;
  await until(() => q("#find-count").textContent.endsWith(`/${n}`), `tb_top's ${n} (is ${q("#find-count").textContent})`);
  key("Escape", inp);
});

test("a narrow hierarchy scrolls sideways, and every row in view still takes the pointer", async () => {
  const root = document.documentElement, old = [root.style.getPropertyValue("--left-w"), root.style.getPropertyValue("--tree-h")];
  root.style.setProperty("--left-w", "120px");
  root.style.setProperty("--tree-h", "90px");
  try {
    const scope = await revealScope("tb_top.u_dut");
    await selectScope(scope);
    await toggle(scope, true);
    const tree = q("#tree");
    await until(() => tree.scrollHeight > tree.clientHeight + 22, "more rows than fit");
    await until(() => tree.scrollWidth > tree.clientWidth, `wider than the pane (${tree.scrollWidth} > ${tree.clientWidth})`);
    // Scrolled so the last row in view sits at the bottom edge.
    tree.scrollTop = tree.scrollHeight;
    const box = tree.getBoundingClientRect();
    const rows = qa("#tree .node").filter((n) => { const r = n.getBoundingClientRect(); return r.height && r.top >= box.top && r.bottom <= box.top + tree.clientHeight; });
    assert(rows.length > 2, `${rows.length} rows in view`);
    for (const n of rows) {
      const r = n.getBoundingClientRect();
      const hit = document.elementFromPoint(box.left + 30, r.top + r.height / 2);
      assert(n.contains(hit), `${n.title}: the pointer finds ${hit?.id || hit?.className}`);
    }
  } finally {
    root.style.setProperty("--left-w", old[0]);
    root.style.setProperty("--tree-h", old[1]);
  }
});
