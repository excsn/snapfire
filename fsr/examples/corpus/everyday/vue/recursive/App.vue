<script setup lang="ts">
defineOptions({ name: 'App' })
defineProps<{ node?: any }>()
</script>
<template><span>{{ (node ?? { n: 'root', kids: [{ n: 'leaf' }] }).n }}<App v-for="k in (node ?? { kids: [{ n: 'leaf' }] }).kids ?? []" :key="k.n" :node="k" /></span><button v-if="!node">b</button></template>
