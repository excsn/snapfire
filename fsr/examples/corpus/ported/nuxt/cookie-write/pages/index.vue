<script setup lang="ts">
const theme = useCookie<string>('theme', { default: () => 'light' })
function flip() { theme.value = theme.value === 'light' ? 'dark' : 'light' }
</script>
<template><button @click="flip">{{ theme }}</button></template>
