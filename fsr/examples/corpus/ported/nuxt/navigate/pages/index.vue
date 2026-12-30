<script setup lang="ts">
async function go() { await navigateTo('/about') }
</script>
<template><button @click="go">Go</button></template>
