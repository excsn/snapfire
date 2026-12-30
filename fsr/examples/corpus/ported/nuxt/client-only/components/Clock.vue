<script setup lang="ts">
const now = ref(new Date().toLocaleTimeString())
</script>
<template><time>{{ now }}</time></template>
