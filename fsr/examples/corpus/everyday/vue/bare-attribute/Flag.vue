<script setup lang="ts">
withDefaults(defineProps<{ on?: boolean; n?: number }>(), { n: 7 })
</script>
<template><b>{{ on ? 'open' : 'shut' }} {{ n }}</b></template>
