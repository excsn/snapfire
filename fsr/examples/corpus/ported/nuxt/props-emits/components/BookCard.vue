<script setup lang="ts">
interface Props { title: string; pages?: number }
const props = withDefaults(defineProps<Props>(), { pages: 100 })
const emit = defineEmits<{ pick: [title: string] }>()
</script>
<template><button @click="emit('pick', props.title)">{{ title }} {{ pages }}</button></template>
