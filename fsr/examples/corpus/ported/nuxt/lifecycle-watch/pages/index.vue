<script setup lang="ts">
const width = ref(0)
const doubled = ref(0)
watch(width, (now) => { doubled.value = now * 2 })
onMounted(() => { width.value = window.innerWidth })
</script>
<template><p>{{ width }} {{ doubled }}</p></template>
