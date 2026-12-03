import test from "node:test";
import assert from "node:assert/strict";
import { parseLoops, parseLoopEntries, formatAge, ageStage, resolveCurrentTerminal, partitionLoops, tabLead, tabLabel, buttonInStrip } from "../integrations/herdr/mods/loops/logic.js";

test("parseLoops and parseLoopEntries handle strings and {t, at} objects", () => {
  assert.deepEqual(parseLoops('[" First ", "", {"t":"Second","at":1700}, 42, null]'), ["First", "Second"]);
  assert.deepEqual(parseLoopEntries('[" First ", {"t":"Second","at":1700}]'), [
    { text: "First", at: null },
    { text: "Second", at: 1700 },
  ]);
  assert.deepEqual(parseLoops(undefined), []);
  assert.deepEqual(parseLoops(""), []);
  assert.deepEqual(parseLoops("{bad-json"), []);
  assert.deepEqual(parseLoops('{"not":"an-array"}'), []);
});

test("formatAge and ageStage format durations and bucket into 4 closing-arc stages", () => {
  assert.equal(formatAge(15_000), "<1m");
  assert.equal(formatAge(15 * 60_000), "15m");
  assert.equal(formatAge(3 * 3_600_000), "3h");
  assert.equal(formatAge(2 * 86_400_000), "2d");
  assert.equal(formatAge(21 * 86_400_000), "3w");

  assert.equal(ageStage(10 * 60_000), 1);
  assert.equal(ageStage(2 * 3_600_000), 2);
  assert.equal(ageStage(2 * 86_400_000), 3);
  assert.equal(ageStage(5 * 86_400_000), 4);
});

test("resolveCurrentTerminal falls back to active tab lead terminal when focused terminal is null", () => {
  const spaces = [
    { id: "sp1", active: false, tabs: [{ id: "tb1", active: true }] },
    { id: "sp2", active: true, tabs: [{ id: "tb2", active: false }, { id: "tb3", active: true }] },
  ];
  const panes = [
    { pane: "p1", tab: "tb3", terminal: "t1", program: { agent: false } },
    { pane: "p2", tab: "tb3", terminal: "t2", program: { agent: true } },
  ];

  assert.equal(resolveCurrentTerminal({ shown: "t9", terminal: "t2", tab: "tb3" }, spaces, panes), "t9");
  assert.equal(resolveCurrentTerminal({ shown: null, terminal: "t1", tab: "tb3" }, spaces, panes), "t1");
  assert.equal(resolveCurrentTerminal({ shown: null, terminal: null, agent: null, tab: "tb3" }, spaces, panes), "t2");
  assert.equal(resolveCurrentTerminal(null, spaces, panes), "t2");
});

test("partitionLoops separates current vs live others, ignores finished, and applies optimistic overrides", () => {
  const now = 1000;
  const terminals = [
    { address: "t8k", state: "live", labels: { "herdr.loops": '["Hans homework?"]' } },
    { address: "rig/t3", state: "live", labels: { "herdr.loops": '[{"t":"What you want & hours","at":500},"12-31 rule"]' } },
    { address: "t99", state: "finished", labels: { "herdr.loops": '["Should not appear"]' } },
    { address: "t50", state: "live", name: "shell-helper", labels: { where: "canape / 1", "herdr.loops": '["Check port"]' } },
  ];
  const agents = [
    { address: "t8k", pane: "p8", space_name: "personal-agent", tab_name: "2", program: { name: "Antigravity" } },
    { address: "rig/t3", pane: "rig/p3", space_name: "pulsify", tab_name: "Pulsify rig handoff", program: { name: "Claude Code" } },
  ];
  const panes = [
    { pane: "p8", terminal: "t8k" },
    { pane: "rig/p3", terminal: "rig/t3" },
  ];

  const res = partitionLoops(terminals, agents, panes, "rig/t3", new Map(), now);
  assert.equal(res.total, 4);
  assert.deepEqual(res.current, [
    { address: "rig/t3", index: 1, text: "12-31 rule", at: null },
    { address: "rig/t3", index: 0, text: "What you want & hours", at: 500 },
  ]);
  assert.deepEqual(res.currentEntries.map((e) => e.text), ["What you want & hours", "12-31 rule"]);
  for (const item of res.current) assert.equal(res.currentEntries[item.index].text, item.text);
  assert.equal(res.others.length, 2);

  const opt = new Map([
    ["rig/t3", { raw: '[{"t":"What you want & hours","at":500},"12-31 rule"]', entries: [{ text: "12-31 rule", at: null }], until: 2000 }],
  ]);
  const resOpt = partitionLoops(terminals, agents, panes, "rig/t3", opt, now);
  assert.equal(resOpt.total, 3);
  assert.deepEqual(resOpt.current, [{ address: "rig/t3", index: 0, text: "12-31 rule", at: null }]);
});

test("tabLead and tabLabel name a tab as sheet-tabs does", () => {
  const claude = { name: "Claude Code", key: "claude", agent: true, icon: "icons/claude.svg" };
  const zsh = { name: "zsh", key: "shell", agent: false, icon: "icons/shell.svg" };
  const panes = [
    { pane: "p1", tab: "tb1", terminal: "t1", title: "~/code", program: zsh },
    { pane: "p2", tab: "tb1", terminal: "t2", title: "✳ Fix the login bug", program: claude },
    { pane: "p3", tab: "tb2", terminal: "t3", title: "~/code/loops", program: zsh },
  ];
  assert.equal(tabLead("tb1", panes).pane, "p2");
  assert.equal(tabLead("tb2", panes).pane, "p3");
  assert.equal(tabLead("tb9", panes), undefined);

  // Unnamed, an agent's tab follows its live title, without its status glyph.
  assert.equal(tabLabel({ name: "1", named: false }, panes[1]), "Fix the login bug");
  // A name the person gave stays.
  assert.equal(tabLabel({ name: "login", named: true }, panes[1]), "login");
  // A title that's a path or the terminal's address tells nothing.
  assert.equal(tabLabel({ name: "1", named: false }, { ...panes[1], title: "~/code/loops" }), "Claude Code");
  assert.equal(tabLabel({ name: "1", named: false }, { ...panes[1], title: "t2" }), "Claude Code");
  // A shell's tab takes its program's name, or "Terminal" with none.
  assert.equal(tabLabel({ name: "2", named: false }, panes[2]), "zsh");
  assert.equal(tabLabel({ name: "2", named: false }, undefined), "Terminal");
});

test("buttonInStrip puts the button just left of Files and Changes, clear of the tabs", () => {
  const mac = { platform: "macos", titlebar: "none", fullscreen: true, buttons: false };
  const tab = (text, more = {}) => ({ active: false, text, icon: true, zoomed: false, status: null, ...more });
  const strip = (width, tabs, more = {}) =>
    buttonInStrip({
      width,
      zoom: 1,
      window: mac,
      trafficLights: [12, 16],
      sidebar: { id: "sidebar", size: { px: 268 } },
      tabs,
      files: 27,
      changes: 51,
      full: 43,
      short: 7,
      ...more,
    });

  // Wide: in line with Files (9 + 14 + 6 + 27 + 9) and Changes (89), 12px in.
  assert.deepEqual(strip(1529, [tab(268, { active: true, status: "done" }), tab(55, { status: "idle" })]), { right: 166, width: 81, compact: false });

  // Tabs reaching toward it: the count alone, then nothing.
  assert.deepEqual(strip(700, [tab(120, { active: true }), tab(160)]), { right: 166, width: 45, compact: true });
  assert.equal(strip(800, [tab(100, { active: true }), tab(100), tab(100), tab(100), tab(100)]), null);

  // Files and Changes showing only their icons: the count alone, beside them.
  assert.deepEqual(strip(300, [tab(40, { active: true })]), { right: 76, width: 45, compact: true });
  // No room for them at all: none for the button either.
  assert.equal(strip(200, [tab(40, { active: true })]), null);

  // Without Files and Changes: at the strip's right end.
  assert.deepEqual(strip(600, [tab(50, { active: true })], { panels: [] }), { right: 12, width: 81, compact: false });

  // The window's own buttons, on Windows, come after them.
  const windows = { platform: "windows", titlebar: "none", fullscreen: false, buttons: true };
  assert.deepEqual(strip(1000, [tab(50, { active: true })], { window: windows }), { right: 282, width: 81, compact: false });

  // With the sidebar hidden, the tabs start past the traffic lights and the button that shows it.
  const hidden = { window: { ...mac, fullscreen: false }, sidebar: { id: "sidebar", hidden: true, size: { px: 268 } } };
  const one = [tab(50, { active: true })];
  assert.deepEqual(strip(521, one, hidden), { right: 166, width: 81, compact: false });
  assert.deepEqual(strip(520, one, hidden), { right: 166, width: 45, compact: true });
  assert.equal(strip(484, one, hidden), null);
});
