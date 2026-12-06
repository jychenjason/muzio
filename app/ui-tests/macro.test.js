// dir: golden/macro
// args: -f run.f -top tb_top -wave sim.fst
// Instances made by a macro: shown where the macro is used, with ＋ to show its expansion.

const node = (path) => qa("#tree .node").find((e) => e.title === path);
const line = (n) => q(`#source .ln[data-line="${n}"]`);
const hlLine = () => q("#source .ln.hl");

test("an Instance made by a macro: the hierarchy goes to the macro's use; + shows the expansion", async () => {
  await until(() => node("tb_top.u_leaf_a"), "the tree");
  click(node("tb_top.u_leaf_a"));
  await until(() => st.source?.scope_path === "tb_top.u_leaf_a" && Number(hlLine()?.dataset.line) === 26, `line 26, the macro's use (is ${hlLine()?.dataset.line})`);
  assert(/`MK_LEAF\(a, clk/.test(hlLine().textContent), hlLine().textContent);
  // + on the lines of the two uses, not on an Instance written out.
  eq(q(".mx", line(26))?.textContent, "+", "+ on line 26");
  eq(q(".mx", line(27))?.textContent, "+", "+ on line 27");
  assert(!q(".mx", line(28)), "none on u_plain's line");
  assert(/MK_LEAF/.test(q(".mx", line(26)).title), q(".mx", line(26)).title);
  assert(!q("#source .mexp-box"), "folded at first");
  click(q(".mx", line(26)));
  const box = await until(() => q("#source .mexp-box"), "the expansion shown");
  eq(box.previousElementSibling, line(26), "right under its line");
  const rows = qa(".mexp", box).map((e) => e.textContent.replace(/\s+$/, ""));
  eq(rows[0], "`MK_LEAF expands to:", "a heading");
  assert(rows.some((r) => /^\s*\) u_leaf_a \($/.test(r)), `the Instance's name: ${rows.join(" | ")}`);
  assert(rows.some((r) => /\.d\(a_d/.test(r)), "P``_d pasted into a_d");
  eq(q(".mx", line(26)).textContent, "−", "− to fold it");
  // Its names are the design's: a_d is a Signal (with its value), u_leaf_a an Instance.
  const ad = qa(".sig", box).find((e) => e.textContent === "a_d");
  assert(ad, "a_d is a link");
  click(ad);
  eq(st.selected, await invoke("signal_by_path", { path: "tb_top.a_d" }), "a click selects tb_top.a_d");
  const inst = q('.inst[data-inst="u_leaf_a"]', box);
  assert(inst, "u_leaf_a is a link");
  const [x, y] = center(inst);
  mouse(inst, "dblclick", x, y, { detail: 2 });
  await until(() => st.source && st.source.module === "leaf" && !st.source.at_instantiation, "leaf's definition");
  // Back at the use, it is still open; − folds it.
  click(node("tb_top.u_leaf_a"));
  await until(() => Number(hlLine()?.dataset.line) === 26 && q("#source .mexp-box"), "still open");
  click(q(".mx", line(26)));
  await until(() => !q("#source .mexp-box"), "folded");
  // The expansion's lines are not source lines: :line still counts the file's.
  eq(qa("#source .ln").length, st.source.text.split("\n").length, "as many .ln as lines");
});

test("an Instance written out: no +; the second use has its own expansion", async () => {
  click(node("tb_top.u_plain"));
  await until(() => st.source?.scope_path === "tb_top.u_plain" && Number(hlLine()?.dataset.line) === 28, "u_plain's line");
  click(q(".mx", line(27)));
  const box = await until(() => q("#source .mexp-box"), "b's expansion");
  assert(qa(".mexp", box).some((e) => /\.en\(1'b0\)/.test(e.textContent) && /\.d\(b_d/.test(box.textContent)), box.textContent);
  click(q(".mx", line(27)));
});
