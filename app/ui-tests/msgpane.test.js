// dir: golden/locals
// args: -f run.f -top tb_top -wave sim.fst
// copy: yes
// The Messages pane: made tall it leaves the signal filter in view; its menu saves and clears it.

test("the bottom pane dragged to the top leaves the signal filter above it", async () => {
  await until(() => st.source && byText("#tree .node", "▸unnamedblk1"), "the hierarchy");
  // A hierarchy made tall first, as a drag of its border would.
  cfg.layout["--tree-h"] = innerHeight;
  applySize("--tree-h", innerHeight);
  const h = q("#wave-pane > .splitter.row");
  const [x, y] = center(h);
  mouse(h, "mousedown", x, y);
  for (const to of [y - 100, y - 300, 0]) { mouse(document, "mousemove", x, to); await sleep(30); }
  mouse(document, "mouseup", x, 0);
  await sleep(100);
  const filter = q("#sig-filter").getBoundingClientRect(), pane = q("#wave-pane").getBoundingClientRect();
  assert(filter.height > 0, "the filter is shown");
  assert(filter.bottom <= pane.top, `the filter ends at ${filter.bottom}, the pane starts at ${pane.top}`);
  const sigs = q("#signals").getBoundingClientRect();
  assert(sigs.bottom <= pane.top + 1, `the signal list ends at ${sigs.bottom}, the pane starts at ${pane.top}`);
  assert(q("#tree").getBoundingClientRect().height >= 50, "some of the hierarchy stays");
  dblclick(h);
});

test("the Messages pane's menu saves the messages to a file", async () => {
  await until(() => qa("#msg-list .msg").length > 0, "a message");
  assert(!q("#msg-clear"), "no Clear button");
  const [x, y] = center(q("#msg-list"));
  mouse(q("#msg-list"), "contextmenu", x, y, { button: 2 });
  await until(() => !q("#ctx-menu").hidden && byText("#ctx-menu > div", "Save messages…"), "the menu item");
  q("#ctx-menu").hidden = true;
  status("saved line"); status("saved line");
  const path = `${st.lastReq.cwd.replace(/\/$/, "")}/msgs`;
  const want = messagesText(), n = qa("#msg-list .msg").length; // before the status line says where they went
  await saveMessages(path);
  const text = await invoke("signals_read", { path: `${path}.log` });
  eq(text, want, "the file holds the messages");
  assert(/^\d\d:\d\d:\d\d saved line ×2$/m.test(text), `the counted line: ${text}`);
  eq(text.trim().split("\n").length, n, "a line a message");
});

test("the Messages pane's menu clears the messages", async () => {
  await until(() => qa("#msg-list .msg").length > 0, "a message");
  const [x, y] = center(q("#msg-list"));
  mouse(q("#msg-list"), "contextmenu", x, y, { button: 2 });
  const item = await until(() => !q("#ctx-menu").hidden && byText("#ctx-menu > div", "Clear messages"), "the menu item");
  mouse(item, "mousedown", x, y);
  eq(qa("#msg-list .msg").length, 0, "messages left");
  assert(q("#ctx-menu").hidden, "the menu closes");
});
