<script setup lang="ts">
import { ref } from 'vue'
const open = ref(false)
</script>
<template><button @click="open = true">open</button><Teleport to="body"><p v-if="open" id="tele">hi</p></Teleport><Transition name="f"><em v-if="open">shown</em></Transition></template>
