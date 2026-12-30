<script setup lang="ts">
import { ref } from 'vue'
import Card from './Card.vue'
const c = ref(1)
</script>
<template><Card><template #top="{ n }">top {{ n }}</template><button @click="c++">body {{ c }}</button></Card></template>
