<script setup lang="ts">
import { useToggle } from './useToggle'
const { on, flip } = useToggle()
</script>
<template><button @click="flip">{{ on ? 'On' : 'Off' }}</button></template>
