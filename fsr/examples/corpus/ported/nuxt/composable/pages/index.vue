<script setup lang="ts">
const { on, flip } = useToggle()
</script>
<template><button @click="flip">{{ on ? 'On' : 'Off' }}</button></template>
