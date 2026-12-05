// dir: golden/locals
// args: -f run.f -top tb_top -wave sim.vcd
// The Signals pane's kinds on a module with a port of each direction (golden/locals' pad).

test("each kind lists its signals of u_pad", async () => {
  await until(() => qa("#tree .node").some((e) => e.textContent.includes("u_pad")), "u_pad in the hierarchy");
  click(qa("#tree .node").find((e) => e.textContent.includes("u_pad")));
  const names = () => qa("#signals .sigrow .nm").map((e) => e.textContent).sort().join(" ");
  await until(() => names() === "DRIVE d io oe q seen", `u_pad's signals (is ${names()})`);
  const menu = q("#sig-kinds-menu"), box = (k) => q(`input[data-kind="${k}"]`, menu);
  const toggle = (k) => { box(k).checked = !box(k).checked; box(k).dispatchEvent(new Event("change", { bubbles: true })); };
  toggle("all");
  for (const [k, want] of [["input", "d oe"], ["output", "q"], ["inout", "io"], ["internal", "seen"], ["parameter", "DRIVE"]]) {
    toggle(k);
    await until(() => names() === want, `${k}: ${want} (is ${names()})`);
    toggle(k);
  }
  // in and inout together: the button names them.
  toggle("input"); toggle("inout");
  await until(() => names() === "d io oe" && q("#sig-kinds").textContent === "in, inout ▾", `in, inout (is ${q("#sig-kinds").textContent})`);
  toggle("all");
  await until(() => names().split(" ").length === 6, "all again");
  // Leave no muzio.rc behind.
  await window.__TAURI__.core.invoke("save_rc", { dir: st.lastReq.cwd, values: { "signals.show": null } });
});
