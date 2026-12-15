declare const require: (id: string) => any;
const { describe, it } = require("node:test");
const assert = require("node:assert/strict");

import { FULL, layout, leaves, neighbor, removeLeaf, splitLeaf, type Leaf } from "../src/lib/panes";
import { encodeOverrides, formatCombo, normalizeCombo, resolveKeybinds } from "../src/lib/keybinds";
import { BUILTIN_SCHEMES, findScheme, hexToRgbTuple, toXtermTheme } from "../src/lib/themes";
import { LOCALES, getStrings, normalizeLocale } from "../src/lib/i18n";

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
  it("defaults to Soplos palette and converts to transparent xterm theme", () => {
    const scheme = findScheme("soplos", []);
    assert.equal(scheme.id, "soplos");
    assert.equal(scheme.background, "#1a1a1a");
    assert.equal(hexToRgbTuple(scheme.background), "26 26 26");

    const xterm = toXtermTheme(scheme);
    assert.equal(xterm.background, "#00000000");
    assert.equal(xterm.blue, "#ef5a33");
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
