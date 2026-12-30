<script setup>
import { computed, reactive, ref } from 'vue'

const state = reactive({ items: ['a', 'b'] })
const count = ref(3)
const sizes = { small: 1, large: 2 }
const total = computed(() => state.items.length)
</script>

<template>
  <b v-for="(letter, i) in 'hey'" :key="i">{{ letter }}{{ i }}</b>
  <i v-for="n in 3" :key="n">{{ n }}</i>
  <i v-for="(n, i) in count" :key="n">{{ n }}{{ i }}</i>
  <u v-for="(size, name, i) in sizes" :key="name">{{ name }}{{ size }}{{ i }}</u>
  <u v-for="size in sizes" :key="size">{{ size }}</u>
  <button @click="state.items.push('c')">{{ total }}</button>
  <p v-show="total > 2" :class="['x', { big: total > 2 }]">more</p>
</template>
