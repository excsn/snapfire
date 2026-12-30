<script setup lang="ts">
const counter = useCounter()
</script>
<template><button @click="counter++">{{ counter }}</button></template>
