<script setup lang="ts">
import { inject, type Ref } from 'vue'
const who = inject<Ref<string>>('who')
</script>
<template><i>{{ who }}</i></template>
