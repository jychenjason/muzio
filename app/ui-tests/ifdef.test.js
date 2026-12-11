// dir: golden/ifdef
// args: -f run.f -top tb_top
// `include's file names as links; text left out by `ifdef dimmed and without links.

const line = (n) => q(`#source .ln[data-line="${n}"]`);
const off = (n) => qa(".off", line(n)).map((e) => e.textContent).join("|");

test("inactive text is dimmed and has no links, also in nested branches; active text keeps them", async () => {
  await until(() => st.source && line(34), "the source");
  for (const [n, name] of [[7, "ifdef FEATURE"], [13, "the nested else"], [25, "elsif"], [4, "outside"]]) {
    eq(off(n), "", `line ${n} active (${name})`);
    assert(q(".sig", line(n)), `line ${n} has links`);
  }
  for (const n of [9, 10, 11, 16, 17, 18, 19, 20, 23, 27]) {
    eq(off(n), line(n).lastElementChild.textContent, `line ${n} inactive`);
    assert(!q(".sig, .kw, .ann", line(n)), `line ${n} has no links`);
  }
  // The directives themselves show as they are.
  for (const n of [6, 8, 12, 14, 15, 21, 22, 24, 26, 28]) assert(!off(n).includes("`"), `line ${n}: ${off(n)}`);
  eq(off(29).trim(), "a[0]", "part of a line");
  eq(qa(".sig", line(29)).map((e) => e.textContent), ["s", "s", "b"], "the rest of it has links");
  const c = (el) => getComputedStyle(el).color;
  assert(c(q(".off", line(17))) !== c(line(7).lastElementChild), "darker");
  // A click on it does nothing.
  st.selected = null;
  const [x, y] = center(q(".off", line(17)));
  mouse(document.elementFromPoint(x, y), "click", x, y);
  eq(st.selected, null);
});

test("a click on an include's file name goes to the file, its names still the Instance's; back returns", async () => {
  eq(qa("#source .inc").map((e) => e.textContent), ['"defs.svh"', '"body.svh"', '"body.svh"', '"defs.svh"'], "the links");
  click(q(".inc", line(30)));
  await until(() => /body\.svh$/.test(st.source.file), "the file");
  assert(/included file/.test(q("#source-title").textContent), q("#source-title").textContent);
  assert(qa(".sig", line(4)).map((e) => e.textContent).join() === "first,clk", `names: ${line(4).textContent}`);
  eq(off(3) + off(6), "", "a branch taken in one of the two inclusions is active");
  assert(off(10).includes("assign third"), "one never taken is not");
  key("ArrowLeft", document.body, { altKey: true });
  await until(() => /tb_top\.sv$/.test(st.source.file) && !navBusy, "back");
  key("ArrowRight", document.body, { altKey: true });
  await until(() => /body\.svh$/.test(st.source.file) && !navBusy, "and forward");
  key("ArrowLeft", document.body, { altKey: true });
  await until(() => /tb_top\.sv$/.test(st.source.file) && !navBusy, "back");
  click(q(".inc", line(2)));
  await until(() => /defs\.svh$/.test(st.source.file), "a file of defines only");
});

test("the editor is chosen from a menu, and kept in muzio.rc", async () => {
  const real = invoke, calls = [];
  const pick = async (re) => {
    click(q("#btn-editor-pick"));
    const item = await until(() => qa("#ctx-menu div").find((d) => re.test(d.textContent)), `${re} in the menu`);
    mouse(item, "mousedown", 0, 0);
  };
  try {
    await pick(/^Other/);
    await until(() => q("#name-dialog").open, "the command asked for");
    q("#name-input").value = "true {line} {file}";
    key("Enter", q("#name-input"));
    await until(() => cfg.editor === "true {line} {file}", "chosen");
    await until(async () => (await real("load_rc", { dir: st.lastReq.cwd })).values.editor === "true {line} {file}", "kept");
    await real("open_external", { file: st.source.file, line: 1, editor: cfg.editor });
    const e = await real("open_external", { file: "x", line: 1, editor: "no-such-editor {file}" }).catch((x) => String(x));
    assert(/cannot run no-such-editor/.test(e), e);
    await pick(/^Default/);
    await until(() => cfg.editor === null, "the default again");
    await until(async () => !(await real("load_rc", { dir: st.lastReq.cwd })).values.editor, "gone from muzio.rc");
  } finally { await real("save_rc", { dir: st.lastReq.cwd, values: { editor: null } }); }
});
