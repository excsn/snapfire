export const useCartStore = defineStore('cart', () => {
  const items = ref<string[]>([])
  const count = computed(() => items.value.length)
  function add(title: string) { items.value.push(title) }
  return { items, count, add }
})
