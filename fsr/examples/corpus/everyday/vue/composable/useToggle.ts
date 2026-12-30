import { ref } from "vue";
export function useToggle(start = false) {
  const on = ref(start);
  const flip = () => { on.value = !on.value; };
  return { on, flip };
}
