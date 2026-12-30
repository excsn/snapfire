<script setup lang="ts">
const picked = ref('')
</script>
<template><BookCard title="Dune" @pick="picked = $event" /><p>{{ picked }}</p></template>
