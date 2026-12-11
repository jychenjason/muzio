// dir: golden/locals
// args: -f run.f -top tb_top -wave sim.fst
// The panes keep their places whatever is shown in them.

test("a source title longer than its pane does not push the hierarchy out of the window", async () => {
  await until(() => st.source && byText("#tree .node", "▸unnamedblk1"), "the hierarchy");
  const root = document.documentElement, leftW = root.style.getPropertyValue("--left-w");
  const tabs = () => [q("#tree"), q("#wave-pane")].map((e) => Math.round(e.getBoundingClientRect().left));
  const before = tabs();
  try {
    root.style.setProperty("--left-w", `${innerWidth - 300}px`);
    for (const name of ["▸unnamedblk1", "▸named_blk"]) {
      const el = byText("#tree .node", name);
      click(el);
      await until(() => q("#source-title").textContent.startsWith(`tb_top.${name.slice(1)}`), name);
      await until(() => q("#source .ln.hl"), "the line");
      const title = q("#source-title");
      assert(title.scrollWidth > title.clientWidth, "the title is too long for the pane");
      eq(tabs(), before, `${name}: the panes' left edges`);
      eq([document.scrollingElement.scrollLeft, document.body.scrollLeft], [0, 0], `${name}: the page is not scrolled`);
      assert(q("#source").getBoundingClientRect().right <= innerWidth + 1, `${name}: the source ends at ${q("#source").getBoundingClientRect().right}, window ${innerWidth}`);
      const edit = q("#source-pane .pane-title button:last-of-type").getBoundingClientRect();
      assert(edit.right <= innerWidth + 1, `${name}: the title's buttons stay in view`);
    }
  } finally { if (leftW) root.style.setProperty("--left-w", leftW); else root.style.removeProperty("--left-w"); }
});
