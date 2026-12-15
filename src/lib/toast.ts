import { writable } from "svelte/store";

/** Short message shown over the terminal, like the "Copied to clipboard" of Ghostty. */
export const toast = writable<{ text: string; id: number } | null>(null);

let counter = 0;
let timer: number | undefined;

export function showToast(text: string, ms = 1600) {
  const id = ++counter;
  toast.set({ text, id });
  clearTimeout(timer);
  timer = window.setTimeout(() => toast.update((t) => (t?.id === id ? null : t)), ms);
}
