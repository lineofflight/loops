// Loops for Herdr, on any layout, stock main included, with no layout of its
// own: a "<n> loops" button for the focused session's open loops; nothing at
// all at none. On a layout with Herdr's tab strip (sheet-tabs, as main has),
// it sits at the strip's right, just left of Files and Changes, drawn as they
// are: an icon and its words, muted, lit under the pointer, selected while the
// list shows. Where they show only their icons, or its words would reach the
// tabs, it shows only the count; where even that would, it goes. Elsewhere it
// sits in the middle of a status bar (workspace-status), or just above the
// window's bottom edge. It stays fixed there and follows the window, zoom,
// layout and tabs as they change. A click opens the list; while it shows, a
// click closes it.
//
// The list opens where the command palette does, as the palette looks and
// works: Herdr's popup frame, its search box (focused, filtering the loops as
// you type) and its rows (closing ring, text, age turning into × under the
// pointer), the first selected, ↑/↓ moving the selection. Enter or a click on
// a row closes the list and pastes that loop into the terminal's prompt,
// without sending it; ⌘⌫ (Ctrl+Backspace elsewhere) dismisses the selected
// loop, as × does, and the list stays open until none are left. Esc or a
// click outside closes it. `loops.toggle` opens or closes it too, for a key
// binding in keys.json.
//
// It starts once per layout, from the palette's "Loops" (mod.open), and comes
// back with that layout and on each start. One mod, four copies: what
// mod.open opens, which opens the kept window and goes; the kept window,
// empty and 0 by 0, which places the button and opens the list; the button;
// and the list. Herdr opens a keyed window where it was last dropped, whatever
// `at` says, so the button's window has no key: the kept window puts it where
// it belongs each time. A mod can't measure text, so the kept window also
// draws, unseen, the strip's tab names and the button's and panels' words, as
// the strip sets them, and reads their widths off their layout.

import { View, div, svg } from "gpui-kit";
import { v_flex, h_flex, InputState, Input, ScrollHandle } from "gpui-base";
import { terminals, agents, panes, spaces, focused, theme, hc, run, props, settings, checking, layout, shared, window, openOverlay, closeOverlay, nextCommand } from "herdr";
import { resolveCurrentTerminal, partitionLoops, formatAge, ageStage, tabLead, tabLabel, buttonInStrip, BUTTON_ROOM } from "./logic.js";

const MOD = "loops";
// The window that places the button: kept, so it comes back on each start
// (and when its layout shows again), with no frame and nothing to see.
const KEEPER = { mod: MOD, kind: "window", key: MOD, keep: true, frame: "none", props: { kept: true } };
// The button, as sheet-tabs draws Files and Changes: 28px tall, 9px in, a
// 14px icon 6px from its words at 12.5px, 7px corners (BUTTON_ROOM in all
// besides the words).
const BUTTON = { height: 28, pad: 9, icon: 14, gap: 6, size: 12.5, radius: 7 };
// sheet-tabs' strip lines its buttons up in a row this tall at its bottom.
const STRIP_ROW = 35;
// Without the strip: a status bar's height where the layout doesn't say, and
// how far above the window's bottom the button sits without a status bar.
const STATUS = 28;
const BOTTOM = 8;
// Herdr makes no window smaller than 48px either way, and lays a smaller
// one's content out at its top left, so the button's window is at least that
// big, kept inside Herdr's, the button placed in it where it belongs.
const SMALLEST = 48;
// The list, as the command palette: its width and place (centered across the
// window, this far down), padding (less below, where the last row's own
// height already leaves room), search box height, row height, and as many
// rows as it shows before scrolling.
const LIST = { width: 620, top: 60, pad: 18, bottom: 12, search: 36, row: 32, shown: 10 };
// How often the button's place is checked against the window and layout.
const FOLLOW = 500;
// A press on the button this soon after the list closed is the one that closed it.
const JUST_CLOSED = 400;

// The kept windows, by the name each gives the button and list it opens; and
// loops dismissed but not yet gone from their label, shared so the button's
// count drops at once too.
const keepers = new Map();
let named = 0;
const optimistic = new Map();
let dismissed = 0;

function loopsDigest(allTerminals) {
  let out = "";
  for (const t of allTerminals) {
    if (t.state === "live" && t.labels?.["herdr.loops"]) {
      out += `${t.address}:${t.labels["herdr.loops"]}|`;
    }
  }
  return out;
}

function stageColor(t, stage) {
  if (stage === 1) return t.dim;
  if (stage === 2) return t.muted;
  if (stage === 3) return t.ansi3 ?? t.working ?? t.muted;
  return t.ansi1 ?? t.blocked ?? t.foreground;
}

function zoom() {
  return Number(settings()?.zoom) || 1;
}

const plural = (n) => `${n} ${n === 1 ? "loop" : "loops"}`;

// A text's key among the measured, medium where it is set in medium weight.
const measureKey = (text, medium) => `${medium ? "m" : "n"}:${text}`;

// The path from the layout's root to the first node `match` accepts.
function pathTo(node, match, trail = []) {
  if (!node || typeof node !== "object") return null;
  const here = [...trail, node];
  if (match(node)) return here;
  for (const child of node.children ?? []) {
    const found = pathTo(child, match, here);
    if (found) return found;
  }
  return null;
}

function findNode(node, id) {
  const path = pathTo(node, (n) => n.id === id);
  return path ? path[path.length - 1] : null;
}

// How far in a node at the end of `path` sits from the window's left, right
// and top: across each row on the way, the fixed-width nodes shown before and
// after it, and down each column, those above it, with their dividers.
function frame(path) {
  let left = 0;
  let right = 0;
  let top = 0;
  for (let i = 0; i < path.length - 1; i++) {
    const parent = path[i];
    if (parent.type !== "row" && parent.type !== "column") continue;
    const divider = parent.divider?.width ?? 0;
    let before = true;
    for (const sibling of parent.children ?? []) {
      if (sibling === path[i + 1]) {
        before = false;
        continue;
      }
      if (sibling.hidden || typeof sibling.size?.px !== "number") continue;
      const room = sibling.size.px + divider;
      if (parent.type === "column") top += before ? room : 0;
      else if (before) left += room;
      else right += room;
    }
  }
  return { left, right, top };
}

// Herdr's window, in the px a mod is written in; null where it can't be measured.
function screen() {
  try {
    const size = globalThis.window.viewport_size();
    const z = zoom();
    return { width: size.width / z, height: size.height / z, z };
  } catch {
    return null;
  }
}

export default class LoopsButton extends View {
  init(_props, cx) {
    this.hoveredKey = null;
    // The kept window's state: the button and list it opened, where it put
    // the button, when the list last closed, the widths it measured, and the
    // copies waiting to hear the list opened or closed.
    this.buttonId = null;
    this.list = null;
    this.placed = null;
    this.listClosedAt = 0;
    this.widths = new Map();
    this.measured = false;
    this.waiting = [];
    // The button's own state: whether the press under way began with the list
    // showing.
    this.pressOpen = false;
    // The button's and the list's: the kept window that opened them.
    this.from = null;
    try { this.firstSeen = JSON.parse(localStorage.getItem("loops.firstSeen") ?? "{}"); } catch { this.firstSeen = {}; }
    if (!this.firstSeen || typeof this.firstSeen !== "object" || Array.isArray(this.firstSeen)) this.firstSeen = {};
    this.lastDigest = loopsDigest(terminals());
    this.lastDismissed = dismissed;
    if (checking()) return;

    const p = props() ?? {};
    // mod.open shows the overlay mod.json describes: this reopens as the kept
    // window, replacing one already open.
    if (!p.kept && !p.button && !p.popup) {
      this.bootstrap = true;
      cx.timer.after(0, () => {
        const id = openOverlay(KEEPER);
        if (p.overlay && p.overlay !== id) closeOverlay(p.overlay);
      });
      return;
    }
    if (p.button || p.popup) {
      this.from = keepers.get(p.button ?? p.popup) ?? null;
      // Its kept window gone, as when the mod was reloaded: nothing to show.
      if (!this.from) {
        cx.timer.after(0, () => closeOverlay(p.overlay));
        return;
      }
      // The button shows whether the list does.
      if (p.button) {
        cx.spawn(async (loopCx) => {
          for (;;) {
            await this.from.next();
            loopCx.notify();
          }
        });
      }
      // The list's search box, as the palette's: it takes the keyboard as the
      // list opens (and again a moment later, as the palette does).
      if (p.popup) {
        this.query = "";
        // The selected row, among those shown, and what was shown last.
        this.at = 0;
        this.shown = [];
        this.scroll = ScrollHandle.new();
        this.input = InputState.new({ placeholder: "Search open loops…" });
        this.input.on("change", (_e, changeCx) => {
          this.query = this.input.value();
          this.at = 0;
          changeCx.notify();
        });
        this.input.on("submit", (_e, submitCx) => this.paste(submitCx, this.shown[this.at]));
        this.handle = cx.focus_handle();
        this.input.focus();
        cx.timer.after(600, () => this.input?.focus());
      }
    } else {
      this.name = String(++named);
      keepers.set(this.name, this);
      // `loops.toggle` (a key binding, or `herdr-app do loops.toggle`) opens or closes the list.
      cx.spawn(async (loopCx) => {
        for (;;) {
          const command = await nextCommand();
          if (command === "toggle" || command === "open") this.toggle(command === "open");
          loopCx.notify();
        }
      });
      // The button goes where it belongs once the words it is placed by are
      // measured, and back there whenever the window or layout changes; back
      // if Herdr closed it; gone while there are no loops.
      cx.timer.every(FOLLOW, (tickCx) => this.follow(tickCx));
    }

    if (!this.name) {
      cx.timer.every(400, (tickCx) => {
        const next = loopsDigest(terminals());
        if (next !== this.lastDigest || dismissed !== this.lastDismissed) {
          this.lastDigest = next;
          this.lastDismissed = dismissed;
          tickCx.notify();
        }
      });
      cx.timer.every(30000, (tickCx) => tickCx.notify());
    }
  }

  // The button and list go with their kept window, so a reload or a layout
  // switch leaves none; the kept window hears when either goes.
  async close() {
    if (this.name) {
      if (this.list) closeOverlay(this.list);
      if (this.buttonId) closeOverlay(this.buttonId);
      this.list = null;
      this.buttonId = null;
      keepers.delete(this.name);
      this.tell();
      return;
    }
    const p = props() ?? {};
    // The search box gives the keyboard back, to the terminal, and goes.
    if (this.input) {
      try { this.input.blur(); } catch {}
      try { this.input.release(); } catch {}
      this.input = null;
    }
    if (this.scroll) {
      try { this.scroll.release(); } catch {}
      this.scroll = null;
    }
    const keeper = this.from;
    if (!keeper || !keepers.has(keeper.name)) return;
    if (p.popup && keeper.list === p.overlay) {
      keeper.list = null;
      keeper.listClosedAt = Date.now();
      keeper.tell();
    }
    if (p.button && keeper.buttonId === p.overlay) keeper.buttonId = null;
  }

  // Wakes the copies waiting for the list to open or close.
  tell() {
    const waiting = this.waiting;
    this.waiting = [];
    for (const wake of waiting) wake();
  }

  next() {
    return new Promise((wake) => this.waiting.push(wake));
  }

  // A text's width as the strip draws it, at 12.5px; an estimate where it
  // isn't measured yet, noted in `unmeasured`.
  width(text, medium = false) {
    const measured = this.widths.get(measureKey(text, medium));
    if (typeof measured === "number") return measured;
    this.unmeasured = true;
    return text.length * 7.5;
  }

  // The words the button is placed by: the shown space's tab names, the
  // shown one's in medium as the strip sets it, Files and Changes, and the
  // button's own, for `n` loops.
  texts(n) {
    const out = [["Files", false], ["Changes", false], [plural(n), false], [String(n), false]];
    const space = spaces().find((s) => s.active);
    const allPanes = panes();
    for (const tab of space?.tabs ?? []) out.push([tabLabel(tab, tabLead(tab.id, allPanes)), tab.active]);
    return out;
  }

  // Those words, unseen and out of the window's way, each reporting its width.
  renderMeasures(n) {
    const keys = new Set();
    const items = [];
    for (const [text, medium] of this.texts(n)) {
      const key = measureKey(text, medium);
      if (keys.has(key)) continue;
      keys.add(key);
      items.push(
        div()
          .id(`measure-${key}`)
          .absolute()
          .top(0)
          .left(0)
          .whitespace_nowrap()
          .text_size(BUTTON.size)
          .when(medium, (el) => el.font_medium())
          .on_size_change(({ width }, sizeCx) => {
            this.widths.set(key, width / zoom());
            this.measured = true;
            this.follow(sizeCx);
          })
          .child(text)
      );
    }
    for (const key of this.widths.keys()) if (!keys.has(key)) this.widths.delete(key);
    return div().id("measures").opacity(0).children(items);
  }

  // Where the button goes now: the window's spot, size and props; null for
  // nowhere, with no loops or no room; undefined where the window can't be
  // measured.
  where() {
    const s = screen();
    if (!s) return undefined;
    const n = this.loops(Date.now()).current.length;
    if (n === 0) return null;
    let root = null;
    try { root = layout(); } catch {}
    const strip = pathTo(root, (node) => node.content?.mod === "sheet-tabs" && !node.hidden);
    return strip ? this.inStrip(s, root, strip, n) : this.inBar(s, root, n);
  }

  // Just left of the strip's Files and Changes, in line with them.
  inStrip(s, root, path, n) {
    const node = path[path.length - 1];
    const box = frame(path);
    const height = typeof node.size?.px === "number" ? node.size.px : 46;
    const space = spaces().find((sp) => sp.active);
    const allPanes = panes();
    const tabs = (space?.tabs ?? []).map((tab) => {
      const lead = tabLead(tab.id, allPanes);
      return { active: tab.active, text: this.width(tabLabel(tab, lead), tab.active), icon: Boolean(lead?.program?.icon), zoomed: Boolean(tab.zoomed), status: tab.status };
    });
    const spot = buttonInStrip({
      width: s.width - box.left - box.right,
      zoom: s.z,
      window: window(),
      trafficLights: root?.traffic_lights,
      sidebar: findNode(root, "sidebar"),
      panels: shared("workspace.panels"),
      tabs,
      files: this.width("Files"),
      changes: this.width("Changes"),
      full: this.width(plural(n)),
      short: this.width(String(n)),
    });
    if (!spot) return null;
    const width = Math.max(spot.width, SMALLEST);
    const right = s.width - box.right - spot.right;
    const top = Math.max(0, box.top + height - SMALLEST);
    const inset = box.top + height - (STRIP_ROW + BUTTON.height) / 2 - top;
    return { x: Math.round((right - width) * s.z), y: Math.round(top * s.z), width, inset, align: "end", compact: spot.compact };
  }

  // In the middle of a status bar, or as tall a bar just above the window's
  // bottom edge.
  inBar(s, root, n) {
    let middle = s.width / 2;
    let bar = { top: s.height - BOTTOM - STATUS, height: STATUS };
    const path = pathTo(root, (node) => node.id === "status" || node.content?.mod === "workspace-status");
    if (path) {
      const node = path[path.length - 1];
      const status = typeof node.size?.px === "number" ? node.size.px : STATUS;
      if (!node.hidden) bar = { top: s.height - status, height: status };
      const { left, right } = frame(path);
      if (left + right < s.width) middle = left + (s.width - left - right) / 2;
    }
    const width = Math.max(BUTTON_ROOM + this.width(plural(n)), SMALLEST);
    const center = Math.min(Math.max(middle, width / 2), s.width - width / 2);
    const top = Math.min(Math.max(bar.top + bar.height / 2 - SMALLEST / 2, 0), s.height - SMALLEST);
    const inset = bar.top + (bar.height - BUTTON.height) / 2 - top;
    return { x: Math.round((center - width / 2) * s.z), y: Math.round(top * s.z), width, inset, align: "center", compact: false };
  }

  // Opens the button where it belongs, in place of the one open, once the
  // words it is placed by are measured; with no loops or no room, only
  // closes that one.
  follow(cx) {
    if (checking()) return;
    this.unmeasured = false;
    const want = this.where();
    if (want === undefined) return;
    if (this.unmeasured && this.measured) {
      cx?.notify();
      return;
    }
    const key = want ? JSON.stringify(want) : null;
    if (key === this.placed && Boolean(this.buttonId) === Boolean(want)) return;
    this.placed = key;
    const previous = this.buttonId;
    this.buttonId = want
      ? openOverlay({
          mod: MOD,
          kind: "window",
          frame: "none",
          width: want.width,
          height: SMALLEST,
          at: { x: want.x, y: want.y },
          props: { button: this.name, inset: want.inset, align: want.align, compact: want.compact },
        })
      : null;
    if (previous) closeOverlay(previous);
  }

  resolveCreatedAtMs(address, text, atSec, nowMs) {
    if (typeof atSec === "number" && atSec > 0) return atSec * 1000;
    const key = `${address}\u0000${text.toLowerCase()}`;
    const existing = this.firstSeen[key];
    if (typeof existing === "number" && existing > 0) return existing;
    this.firstSeen[key] = nowMs;
    if (!checking()) {
      try { localStorage.setItem("loops.firstSeen", JSON.stringify(this.firstSeen)); } catch {}
    }
    return nowMs;
  }

  // The focused session's loops, each with its age.
  loops(now) {
    const allPanes = panes();
    const currentTerminal = resolveCurrentTerminal(focused(), spaces(), allPanes);
    const found = partitionLoops(terminals(), agents(), allPanes, currentTerminal, optimistic, now);
    for (const item of found.current) {
      item.createdMs = this.resolveCreatedAtMs(item.address, item.text, item.at, now);
      item.ageMs = Math.max(0, now - item.createdMs);
      item.stage = ageStage(item.ageMs);
    }
    return found;
  }

  toggle(openOnly = false) {
    if (this.list) {
      if (!openOnly) this.closeList();
      return;
    }
    this.openList();
  }

  closeList() {
    if (!this.list) return;
    const list = this.list;
    this.list = null;
    this.listClosedAt = Date.now();
    closeOverlay(list);
    this.tell();
  }

  // Opens the list where the command palette opens: a popup in Herdr's frame,
  // as wide as the palette where the window has room, centered across it,
  // LIST.top down.
  openList() {
    const s = screen();
    if (!s || this.list) return;
    const width = Math.floor(Math.min(LIST.width, s.width - 16));
    this.list = openOverlay({
      mod: MOD,
      kind: "popup",
      width,
      at: { x: Math.round(((s.width - width) / 2) * s.z), y: Math.round(LIST.top * s.z) },
      props: { popup: this.name },
    });
    this.tell();
  }

  // Closes the list and puts `item`'s text in the terminal's prompt, by way of
  // the clipboard and Herdr's own paste, so it isn't sent. The loop stays.
  paste(cx, item) {
    if (!item || !this.from) return;
    cx.write_to_clipboard(item.text);
    try { this.input?.blur(); } catch {}
    this.from.closeList();
    run("terminal.paste");
  }

  // Dismisses a loop, at once on screen and then in its label; the list
  // closes once the session has none left.
  dismiss(cx, address, raw, entries, index) {
    const now = Date.now();
    const next = entries.filter((_, i) => i !== index);
    optimistic.set(address, { raw, entries: next, until: now + 3000 });
    dismissed++;
    this.hoveredKey = null;
    cx.notify();
    if (next.length === 0 && (props() ?? {}).popup) this.from?.closeList();
    if (checking()) return;
    const serialized = next.map((e) => (e.at ? { t: e.text, at: e.at } : { t: e.text }));
    const arg = serialized.length ? `herdr.loops=${JSON.stringify(serialized)}` : "herdr.loops=";
    cx.spawn(async (innerCx) => {
      try {
        await hc(["label", address, arg]);
      } catch {}
      innerCx.notify();
    });
  }

  dismissButton(t, id, address, raw, entries, index) {
    return div()
      .id(id)
      .w(26)
      .h(18)
      .flex_none()
      .flex()
      .items_center()
      .justify_end()
      .pr(2)
      .rounded(5)
      .cursor_pointer()
      .text_color(t.muted)
      .hover((s) => s.text_color(t.foreground))
      .on_mouse_down("left", (_e, cx) => cx.stop_propagation())
      .on_click((_e, cx) => {
        cx.stop_propagation();
        this.dismiss(cx, address, raw, entries, index);
      })
      .child(svg("mods/pane/close.svg").size(11));
  }

  // The button, as the strip draws Files and Changes: muted, lit under the
  // pointer, selected while the list shows, and the count alone where
  // `compact`, its words then in a tooltip. Its window keeps it where the
  // kept window put it, at its right edge (in the strip) or in its middle.
  // It stays put: every press on its window is stopped, so Herdr never drags
  // it. A click opens the list; one while it shows (or that just closed it,
  // as a press outside a popup does) does nothing more.
  renderButton(t, n, { on = false, compact = false, inset = 0, align = "end" } = {}) {
    const keeper = this.from;
    return div()
      .id("button-room")
      .size_full()
      .flex()
      .items_start()
      .when(align === "center", (el) => el.justify_center())
      .when(align !== "center", (el) => el.justify_end())
      .pt(inset)
      .on_mouse_down("left", (_e, cx) => cx.stop_propagation())
      .child(
        h_flex()
          .id("loops-button")
          .h(BUTTON.height)
          .px(BUTTON.pad)
          .gap(BUTTON.gap)
          .flex_none()
          .items_center()
          .rounded(BUTTON.radius)
          .text_size(BUTTON.size)
          .when(on, (el) => el.bg(t.selected))
          .text_color(on ? t.foreground : t.muted)
          .hover((s) => s.bg(t.hover))
          .accessibility_label(plural(n))
          .when(compact, (el) => el.tooltip(plural(n)))
          .on_mouse_down("left", () => {
            this.pressOpen = Boolean(keeper?.list) || Date.now() - (keeper?.listClosedAt ?? 0) < JUST_CLOSED;
          })
          .on_click(() => {
            const open = this.pressOpen;
            this.pressOpen = false;
            if (!open) keeper?.openList();
          })
          .child(svg("mods/loops/loops.svg").size(BUTTON.icon))
          .child(compact ? String(n) : plural(n))
      );
  }

  // The list, as the command palette lays out its own: padding, its search
  // box, and rows of its height and type, muted until selected or under the
  // pointer, scrolling past as many rows as it shows; the loops whose text
  // holds what was typed, in any case. Its keys, the search box focused or
  // not: ↑/↓ (round at the ends, kept in view), ⌘⌫ to dismiss the selected
  // loop, Esc to close; Enter is the search box's submit.
  renderList(t, current, currentRaw, currentEntries) {
    const query = (this.query ?? "").trim().toLowerCase();
    const shown = query ? current.filter((item) => item.text.toLowerCase().includes(query)) : current;
    this.at = Math.min(this.at ?? 0, Math.max(0, shown.length - 1));
    this.shown = shown;
    const rows = shown.map((item, i) => {
      const rowKey = `${item.address}:${item.index}`;
      const isHovered = this.hoveredKey === rowKey;
      const on = i === this.at;
      const ageText = formatAge(item.ageMs);
      const arcColor = stageColor(t, item.stage);
      return h_flex()
        .id(`loop-cur-${item.address}-${item.index}`)
        .h(LIST.row)
        .flex_none()
        .mx(6)
        .px(10)
        .gap(10)
        .items_center()
        .rounded(7)
        .cursor_pointer()
        .text_size(12.8)
        .when(on, (el) => el.bg(t.selected))
        .hover((s) => s.bg(t.hover))
        .on_hover((over, cx) => {
          if (over) this.hoveredKey = rowKey;
          else if (this.hoveredKey === rowKey) this.hoveredKey = null;
          cx.notify();
        })
        .on_click((_e, cx) => this.paste(cx, item))
        .tooltip(`${ageText} · ${item.text}`)
        .child(svg(`mods/loops/arc-${item.stage}.svg`).size(12).flex_none().text_color(arcColor))
        .child(div().flex_1().min_w(0).truncate().text_color(on || isHovered ? t.foreground : t.muted).child(item.text))
        .when(!isHovered, (row) =>
          row.child(div().w(26).flex_none().text_right().text_size(11.5).text_color(item.stage >= 3 ? arcColor : t.dim).child(ageText))
        )
        .when(isHovered, (row) =>
          row.child(this.dismissButton(t, `dismiss-cur-${item.address}-${item.index}`, item.address, currentRaw, currentEntries, item.index))
        );
    });
    const empty = current.length === 0 ? "No open loops in this session" : `Nothing matches "${this.query.trim()}".`;
    return v_flex()
      .id("loops")
      .when(Boolean(this.handle), (el) => el.track_focus(this.handle))
      .w_full()
      .min_h(0)
      .pt(LIST.pad)
      .px(LIST.pad)
      .pb(LIST.bottom)
      .gap(10)
      .bg(t.popover)
      .on_key_down((e, cx) => {
        const count = this.shown.length;
        if (e.key === "escape") {
          cx.stop_propagation();
          this.from?.closeList();
        } else if ((e.key === "down" || e.key === "up") && count) {
          cx.stop_propagation();
          this.at = (this.at + (e.key === "down" ? 1 : count - 1)) % count;
          this.scroll?.scroll_to_item(this.at);
          cx.notify();
        } else if (e.key === "backspace" && (e.modifiers?.platform || (window()?.platform !== "macos" && e.modifiers?.control)) && count) {
          // ⌘⌫ on macOS, Ctrl+Backspace elsewhere; Backspace alone edits the search.
          cx.stop_propagation();
          const item = this.shown[this.at];
          this.dismiss(cx, item.address, currentRaw, currentEntries, item.index);
        }
      })
      .child(
        h_flex()
          .h(LIST.search)
          .flex_none()
          .px(10)
          .gap(10)
          .items_center()
          .rounded(9)
          .border_1()
          .border_color(t.accent)
          .bg(t.background)
          .child(svg("mods/workspace-chrome/search.svg").size(16).text_color(t.dim))
          .when(Boolean(this.input), (el) => el.child(Input.new(this.input).flex_1().h_full().text_size(12.8).text_color(t.foreground)))
          .when(!this.input, (el) => el.child(div().flex_1().text_size(12.8).text_color(t.dim).child("Search open loops…")))
          .child(div().text_size(11).text_color(t.dim).child("Esc"))
      )
      .child(
        rows.length
          ? v_flex()
              .id("loops-rows")
              .when(rows.length > LIST.shown, (el) => el.h(LIST.shown * LIST.row).overflow_y_scrollbar().when(Boolean(this.scroll), (s) => s.track_scroll(this.scroll)))
              .children(rows)
          : div().px(16).py(14).text_size(13).text_color(t.dim).child(empty)
      );
  }

  render() {
    const p = props() ?? {};
    // What mod.open opens is empty; so is the kept window, but for the words
    // it measures, unseen.
    if (this.bootstrap || ((p.button || p.popup) && !this.from)) return div();
    const { current, currentRaw, currentEntries } = this.loops(Date.now());
    if (this.name) return this.renderMeasures(current.length);
    const t = theme();
    if (p.popup) return this.renderList(t, current, currentRaw, currentEntries);
    if (p.button) {
      if (current.length === 0) return div();
      return this.renderButton(t, current.length, { on: Boolean(this.from.list), compact: Boolean(p.compact), inset: p.inset ?? 0, align: p.align });
    }
    // A check renders this: the button as it shows, and the words measured.
    const n = Math.max(current.length, 1);
    return div().child(this.renderButton(t, n)).child(this.renderMeasures(n));
  }
}
