<script setup lang="ts">
const router = useRouter()
function go() { router.push('/about') }
</script>
<template><button @click="go">Go</button></template>
