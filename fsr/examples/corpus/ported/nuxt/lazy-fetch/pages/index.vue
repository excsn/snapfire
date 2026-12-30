<script setup lang="ts">
const { data: books, status } = await useLazyFetch('/api/books')
</script>
<template><p v-if="status === 'pending'">Loading</p><ul v-else><li v-for="b in books" :key="b.id">{{ b.title }}</li></ul></template>
