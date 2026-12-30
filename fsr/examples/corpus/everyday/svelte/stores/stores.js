import { writable, derived } from 'svelte/store';
function createCount() {
  const { subscribe, update } = writable(3);
  return { subscribe, increment: () => update((n) => n + 1) };
}
export const count = createCount();
export const plain = writable(4);
export const twice = derived(plain, ($p) => $p * 2);
