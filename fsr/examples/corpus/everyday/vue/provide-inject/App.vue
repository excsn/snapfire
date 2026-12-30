<script setup lang="ts">
import { provide, ref } from 'vue'
import Child from './Child.vue'
const who = ref('Ada'); provide('who', who)
</script>
<template><Child /><button @click="who = 'Bo'">b</button></template>
