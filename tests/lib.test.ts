declare const require: (id: string) => any;
const { describe, it } = require("node:test");
const assert = require("node:assert/strict");

import { FULL, layout, leaves, neighbor, removeLeaf, splitLeaf, type Leaf } from "../src/lib/panes";
import { encodeOverrides, formatCombo, normalizeCombo, resolveKeybinds } from "../src/lib/keybinds";
import { BUILTIN_SCHEMES, findScheme, hexToRgbTuple } from "../src/lib/themes";
import { LOCALES, getStrings, normalizeLocale } from "../src/lib/i18n";
import { encodeKey, pasteText } from "../src/lib/term/keys";

const leaf = (id: number): Leaf => ({ kind: "leaf", id, start: null, cwd: null, title: `p${id}` });

describe("panes", () => {
  it("splits, lays out, finds neighbors, and removes leaves", () => {
    const root1 = splitLeaf(leaf(1), 1, "row", leaf(2));
    const root2 = splitLeaf(root1, 2, "col", leaf(3));
    assert.deepEqual(
      leaves(root2).map((l) => l.id),
      [1, 2, 3],
    );

    const lay = layout(root2, FULL);
    assert.equal(lay.panes.length, 3);
    assert.equal(lay.dividers.length, 2);
    assert.equal(neighbor(lay.panes, 1, 1, 0), 2);
    assert.equal(neighbor(lay.panes, 2, 0, 1), 3);

    const afterRemove = removeLeaf(root2, 2);
    assert.ok(afterRemove);
    assert.deepEqual(
      leaves(afterRemove).map((l) => l.id),
      [1, 3],
    );
    assert.equal(removeLeaf(leaf(1), 1), null);
  });
});

describe("keybinds", () => {
  it("normalizes, resolves overrides, and encodes diffs", () => {
    assert.equal(normalizeCombo("Shift+Control+M"), "ctrl+shift+m");
    const resolved = resolveKeybinds(["ctrl+shift+m=toggle_tab_overview"]);
    assert.equal(resolved.toggle_tab_overview, "ctrl+shift+m");
    assert.equal(resolved.new_tab, "ctrl+shift+t");

    assert.deepEqual(encodeOverrides(resolved), ["ctrl+shift+m=toggle_tab_overview"]);
    assert.equal(formatCombo("ctrl+shift+arrowleft"), "Ctrl+Shift+←");
  });
});

describe("themes", () => {
  it("defaults to the Soplos palette", () => {
    const scheme = findScheme("soplos", []);
    assert.equal(scheme.id, "soplos");
    assert.equal(scheme.background, "#1a1a1a");
    assert.equal(hexToRgbTuple(scheme.background), "26 26 26");
    assert.equal(scheme.blue, "#ef5a33");
    assert.ok(BUILTIN_SCHEMES.length >= 7);
  });
});

describe("i18n", () => {
  it("supports all 8 native Soplos languages", () => {
    assert.deepEqual(Object.keys(LOCALES).sort(), ["de", "en", "es", "fr", "it", "pt", "ro", "ru"]);
    assert.equal(normalizeLocale("es_ES.UTF-8"), "es");
    assert.equal(normalizeLocale("unknown"), "en");
    assert.equal(getStrings("system", "es").settings, "Ajustes");
    assert.equal(getStrings("en", "es").settings, "Settings");
  });
});

describe("keys", () => {
  (globalThis as any).KeyboardEvent = { DOM_KEY_LOCATION_NUMPAD: 3 };
  const modes = { appCursor: false, appKeypad: false };
  const press = (key: string, init: Record<string, unknown> = {}) =>
    encodeKey(
      { key, ctrlKey: false, altKey: false, shiftKey: false, metaKey: false, location: 0, getModifierState: () => false, ...init } as unknown as KeyboardEvent,
      modes,
    );

  it("sends plain text as the key reports it, a space included", () => {
    assert.equal(press(" "), " ");
    assert.equal(press("a"), "a");
    assert.equal(press("A", { shiftKey: true }), "A");
    assert.equal(press("ñ"), "ñ");
    assert.equal(press("😀"), "😀");
  });

  it("sends AltGr characters as text", () => {
    const altGr = { altKey: true, ctrlKey: true, getModifierState: (m: string) => m === "AltGraph" };
    assert.equal(press("~", altGr), "~");
    assert.equal(press("@", altGr), "@");
  });

  it("leaves dead keys and modifiers to the input method", () => {
    assert.equal(press("Dead"), null);
    assert.equal(press("Shift", { shiftKey: true }), null);
    assert.equal(press("Control", { ctrlKey: true }), null);
  });

  it("sends control codes and meta prefixes", () => {
    assert.equal(press("c", { ctrlKey: true }), "\x03");
    assert.equal(press("[", { ctrlKey: true }), "\x1b");
    assert.equal(press("f", { altKey: true }), "\x1bf");
    assert.equal(press("Enter"), "\r");
    assert.equal(press("Backspace"), "\x7f");
    assert.equal(press("Tab", { shiftKey: true }), "\x1b[Z");
    assert.equal(press("Escape"), "\x1b");
  });

  it("sends cursor and function keys as xterm does", () => {
    assert.equal(press("ArrowUp"), "\x1b[A");
    assert.equal(press("ArrowLeft", { ctrlKey: true }), "\x1b[1;5D");
    assert.equal(press("Delete"), "\x1b[3~");
    assert.equal(press("PageUp", { shiftKey: true }), "\x1b[5;2~");
    assert.equal(press("F1"), "\x1bOP");
    assert.equal(press("F5"), "\x1b[15~");
    assert.equal(encodeKey({ key: "ArrowUp", ctrlKey: false, altKey: false, shiftKey: false, metaKey: false, location: 0, getModifierState: () => false } as unknown as KeyboardEvent, { appCursor: true, appKeypad: false }), "\x1bOA");
  });

  it("frames pasted text when the program asked for it", () => {
    assert.equal(pasteText("a\nb", false), "a\rb");
    assert.equal(pasteText("a\nb", true), "\x1b[200~a\rb\x1b[201~");
    assert.equal(pasteText("x\x1b[201~y", true), "\x1b[200~xy\x1b[201~");
  });
});
