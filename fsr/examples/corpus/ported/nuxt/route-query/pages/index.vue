<script setup lang="ts">
const route = useRoute()
const name = computed(() => route.query.name ?? 'Ada')
</script>
<template><p>Hello {{ name }}</p></template>
