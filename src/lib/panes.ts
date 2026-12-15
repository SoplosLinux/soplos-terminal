// The panes of a tab: a binary tree. A leaf is one shell; a split puts two
// nodes side by side ("row") or one over the other ("col").

export interface Leaf {
  kind: "leaf";
  id: number;
  /** Directory the shell starts in. */
  start: string | null;
  /** Directory it is in now. */
  cwd: string | null;
  title: string;
  /** Command to run instead of the shell (only the first pane, from `-e`). */
  run?: string[] | null;
}

export interface Split {
  kind: "split";
  dir: "row" | "col";
  /** Share of the space the first node gets, 0 to 1. */
  ratio: number;
  a: Node;
  b: Node;
}

export type Node = Leaf | Split;

/** A rectangle as fractions of the area of the tab. */
export interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

export const FULL: Rect = { x: 0, y: 0, w: 1, h: 1 };

export interface Layout {
  panes: { leaf: Leaf; rect: Rect }[];
  dividers: { split: Split; rect: Rect }[];
}

export function leaves(node: Node): Leaf[] {
  return node.kind === "leaf" ? [node] : [...leaves(node.a), ...leaves(node.b)];
}

export function layout(node: Node, rect: Rect = FULL, out: Layout = { panes: [], dividers: [] }): Layout {
  if (node.kind === "leaf") {
    out.panes.push({ leaf: node, rect });
    return out;
  }
  out.dividers.push({ split: node, rect });
  if (node.dir === "row") {
    const w = rect.w * node.ratio;
    layout(node.a, { ...rect, w }, out);
    layout(node.b, { ...rect, x: rect.x + w, w: rect.w - w }, out);
  } else {
    const h = rect.h * node.ratio;
    layout(node.a, { ...rect, h }, out);
    layout(node.b, { ...rect, y: rect.y + h, h: rect.h - h }, out);
  }
  return out;
}

/** Replace the leaf `id` by a split holding it and `fresh`. */
export function splitLeaf(node: Node, id: number, dir: "row" | "col", fresh: Leaf): Node {
  if (node.kind === "leaf") {
    return node.id === id ? { kind: "split", dir, ratio: 0.5, a: node, b: fresh } : node;
  }
  return { ...node, a: splitLeaf(node.a, id, dir, fresh), b: splitLeaf(node.b, id, dir, fresh) };
}

/** Take the leaf `id` out; its sibling takes the room. Null when it was the only one. */
export function removeLeaf(node: Node, id: number): Node | null {
  if (node.kind === "leaf") return node.id === id ? null : node;
  const a = removeLeaf(node.a, id);
  const b = removeLeaf(node.b, id);
  if (!a) return b;
  if (!b) return a;
  return { ...node, a, b };
}

/** The pane next to `from` in a direction (dx, dy are -1, 0 or 1), or null. */
export function neighbor(panes: Layout["panes"], from: number, dx: number, dy: number): number | null {
  const here = panes.find((p) => p.leaf.id === from);
  if (!here) return null;
  const cx = here.rect.x + here.rect.w / 2;
  const cy = here.rect.y + here.rect.h / 2;
  let best: { id: number; score: number } | null = null;
  for (const p of panes) {
    if (p.leaf.id === from) continue;
    const ox = p.rect.x + p.rect.w / 2 - cx;
    const oy = p.rect.y + p.rect.h / 2 - cy;
    const along = dx !== 0 ? ox * dx : oy * dy;
    const across = dx !== 0 ? Math.abs(oy) : Math.abs(ox);
    if (along <= 0.01) continue;
    const score = along + across * 2;
    if (!best || score < best.score) best = { id: p.leaf.id, score };
  }
  return best ? best.id : null;
}
