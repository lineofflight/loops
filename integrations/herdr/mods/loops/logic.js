// Pure helpers for parsing, aging, and partitioning Herdr open loops.

export function parseLoopEntries(raw) {
  if (!raw || typeof raw !== "string") return [];
  let parsed;
  try {
    parsed = JSON.parse(raw);
  } catch {
    return [];
  }
  if (!Array.isArray(parsed)) return [];
  const out = [];
  for (const item of parsed) {
    if (typeof item === "string") {
      const cleaned = item.replace(/\s+/g, " ").trim();
      if (cleaned) out.push({ text: cleaned, at: null });
    } else if (item && typeof item === "object" && typeof item.t === "string") {
      const cleaned = item.t.replace(/\s+/g, " ").trim();
      if (cleaned) {
        const at = typeof item.at === "number" && item.at > 0 ? Math.floor(item.at) : null;
        out.push({ text: cleaned, at });
      }
    }
  }
  return out;
}

export function parseLoops(raw) {
  return parseLoopEntries(raw).map((e) => e.text);
}

export function formatAge(ms) {
  const safe = Math.max(0, ms);
  const m = Math.floor(safe / 60000);
  if (m < 1) return "<1m";
  if (m < 60) return `${m}m`;
  const h = Math.floor(m / 60);
  if (h < 24) return `${h}h`;
  const d = Math.floor(h / 24);
  return d < 14 ? `${d}d` : `${Math.floor(d / 7)}w`;
}

export function ageStage(ms) {
  const safe = Math.max(0, ms);
  if (safe < 3600 * 1000) return 1;
  if (safe < 24 * 3600 * 1000) return 2;
  if (safe < 3 * 24 * 3600 * 1000) return 3;
  return 4;
}

export function resolveCurrentTerminal(focusedObj, spacesList, panesList) {
  if (focusedObj?.shown) return focusedObj.shown;
  if (focusedObj?.terminal) return focusedObj.terminal;
  if (focusedObj?.agent) return focusedObj.agent;

  const activeTabId =
    focusedObj?.tab ??
    spacesList?.find((s) => s.active)?.tabs?.find((t) => t.active)?.id ??
    null;

  if (!activeTabId || !Array.isArray(panesList)) return null;
  const tabPanes = panesList.filter((p) => p.tab === activeTabId && p.terminal);
  const agentPane = tabPanes.find((p) => p.program?.agent);
  return (agentPane ?? tabPanes[0])?.terminal ?? null;
}

function formatAgentLabel(agent, terminal) {
  if (agent) {
    const space = agent.space_name || "";
    const tab = agent.tab_name || "";
    const prog = agent.program?.name || "";
    const detail = tab && tab !== prog ? tab : "";
    if (space && detail) return `${space} · ${detail}`;
    if (space) return space;
    if (detail) return detail;
  }
  return terminal?.labels?.where || terminal?.name || terminal?.title || terminal?.address || "";
}

export function partitionLoops(terminalsList, agentsList, panesList, currentTerminal, optimisticMap, now = Date.now()) {
  const agentByAddr = new Map((agentsList ?? []).map((a) => [a.address, a]));
  const paneByTerm = new Map();
  for (const p of panesList ?? []) {
    if (p.terminal && !paneByTerm.has(p.terminal)) paneByTerm.set(p.terminal, p);
  }

  const current = [];
  let currentRaw = "";
  let currentEntries = [];
  const others = [];
  let total = 0;

  for (const t of terminalsList ?? []) {
    if (t.state !== "live") continue;
    const raw = t.labels?.["herdr.loops"] ?? "";
    let entries;
    const opt = optimisticMap?.get(t.address);
    if (opt && opt.raw === raw && now < opt.until) {
      entries = opt.entries ?? (opt.loops ?? []).map((text) => ({ text, at: null }));
    } else {
      if (opt) optimisticMap.delete(t.address);
      entries = parseLoopEntries(raw);
    }
    if (!entries.length) continue;

    const loops = entries.map((e) => e.text);
    total += entries.length;
    if (t.address === currentTerminal) {
      currentRaw = raw;
      currentEntries = entries;
      // Newest first: last stored entry on top. index stays the stored position.
      for (let i = entries.length - 1; i >= 0; i--) {
        current.push({
          address: t.address,
          index: i,
          text: entries[i].text,
          at: entries[i].at,
        });
      }
    } else {
      const ag = agentByAddr.get(t.address);
      const pn = paneByTerm.get(t.address);
      const machine = t.address.includes("/") ? t.address.split("/")[0] : null;
      others.push({
        address: t.address,
        pane: ag?.pane ?? pn?.pane ?? null,
        program: ag?.program ?? pn?.program ?? t.program ?? null,
        label: formatAgentLabel(ag, t),
        machine,
        raw,
        loops,
        entries,
      });
    }
  }

  return { current, currentRaw, currentLoops: currentEntries.map((e) => e.text), currentEntries, others, total };
}

// Herdr's main layout draws its tab strip with the sheet-tabs mod. What
// follows is that mod's own reckoning, as Herdr 0.1.20 ships it, for the loops
// button to sit just left of the strip's Files and Changes without reaching
// its tabs.

const cleanTitle = (s) => (s ?? "").replace(/^[^\p{L}\p{N}\p{Ps}\p{Pi}]+/u, "").replace(/^\[ [!.] \] /, "").trim();

// The pane a tab is named after: its first agent's, else its first.
export function tabLead(tabId, panesList) {
  const list = panesList ?? [];
  return list.find((p) => p.tab === tabId && p.program?.agent) ?? list.find((p) => p.tab === tabId);
}

// A tab's name in the strip: one Herdr named follows its agent's live title,
// as the agents list does; a name the person gave stays.
export function tabLabel(tab, lead) {
  const prog = lead?.program?.name;
  const base = tab.named ? tab.name : prog ?? "Terminal";
  if (!lead?.program?.agent) return base;
  const live = cleanTitle(lead.title);
  const path = /^[~/]|^[A-Za-z]:\\/.test((lead.title ?? "").replace(/^[^\p{L}\p{N}~/]+/u, ""));
  const telling = live && live !== lead.terminal && live !== prog && !path && !live.includes("@") && live.toLowerCase() !== lead.program.key;
  return (tab.name === prog || !tab.named) && telling ? live : base;
}

// A panel button's width besides its words: 9px in at each side, and a 14px
// icon 6px from the words. Without words, it is 32px wide.
export const BUTTON_ROOM = 9 + 14 + 6 + 9;
// The least room left between the strip's + button and the loops button.
const CLEAR = 8;

// Where the loops button goes in a sheet-tabs strip `width` wide: its right
// edge `right` px in from the strip's, `width` wide, `compact` (the count
// alone) where Files and Changes show only their icons or the words don't
// fit; null where the strip shows no panel buttons or the button would reach
// its tabs. `tabs` are the shown space's, each with `text`, its name's width
// as drawn; `files`, `changes`, `full` and `short` are the widths of "Files",
// "Changes", "<n> loops" and "<n>" as drawn. `window` is herdr's window(),
// `sidebar` the layout's sidebar node, `panels` shared("workspace.panels").
export function buttonInStrip(s) {
  const zoom = s.zoom || 1;
  const win = s.window ?? {};
  const sidebar = s.sidebar;
  const lights =
    win.platform === "macos" && win.titlebar === "none" && !win.fullscreen && Array.isArray(s.trafficLights)
      ? Math.max(0, (s.trafficLights[0] + 64) / zoom - (sidebar?.hidden ? 0 : sidebar?.size?.px ?? 0))
      : 0;
  const captions = win.buttons ? 3 * (win.platform === "windows" ? 28 : 22) + 2 * 8 + 16 : 0;
  const restore = sidebar?.hidden ? 28 : 0;
  const compact = s.width - Math.max(11, lights) - 12 - captions - restore - 28 < 90;
  const left = Math.max(compact ? 4 : 11, lights);
  const right = compact ? 4 : 12;
  const captionWidth = win.buttons && compact ? 3 * 20 + 2 * 4 : captions;
  const tabRoom = s.width - left - right - restore - captionWidth - 28;
  const panels = Array.isArray(s.panels) ? s.panels : ["files", "changes"];
  const files = panels.includes("files");
  const changes = panels.includes("changes");
  const labelled = (files ? 64 : 0) + (changes ? 86 : 0);
  const bare = (files + changes) * 32;
  const labels = tabRoom >= 110 + labelled;
  if (!labels && tabRoom < 110 + bare) return null;
  const tabWidth = tabRoom - (labels ? labelled : bare);
  const narrow = tabWidth < 145;

  // How far the tabs, and the + button after them, reach from the strip's left.
  let reach = left + restore + 28;
  for (const tab of s.tabs ?? []) {
    const squeeze = tab.active && narrow;
    const parts = [Math.min(tab.text, 170)];
    if (tab.icon) parts.push(14);
    if (!squeeze && tab.zoomed) parts.push(12);
    if (!squeeze && tab.status === "working") parts.push(12);
    if (!squeeze && (tab.status === "blocked" || tab.status === "done")) parts.push(6);
    if (tab.active && !squeeze) parts.push(12);
    const gap = squeeze ? 4 : 7;
    let drawn = 2 * (squeeze ? 4 : 13) + parts.reduce((a, b) => a + b, 0) + (parts.length - 1) * gap;
    if (tab.active) drawn = Math.min(drawn, Math.max(0, tabWidth - (compact ? 0 : 18)));
    reach += drawn + (tab.active && !compact ? 18 : 0);
  }

  const panel = (text) => (labels ? BUTTON_ROOM + text : 32);
  const end = right + captionWidth + (files ? panel(s.files) : 0) + (changes ? panel(s.changes) : 0);
  const room = s.width - end - reach - CLEAR;
  if (labels && BUTTON_ROOM + s.full <= room) return { right: end, width: BUTTON_ROOM + s.full, compact: false };
  if (BUTTON_ROOM + s.short <= room) return { right: end, width: BUTTON_ROOM + s.short, compact: true };
  return null;
}
