<script setup lang="ts">
const { data: books } = await useFetch('/api/books')
const find = ref('')
const shown = computed(() => (books.value ?? []).filter((b) => b.title.includes(find.value)))
</script>
<template><input v-model="find"><ul><li v-for="b in shown" :key="b.id">{{ b.title }}</li></ul></template>
