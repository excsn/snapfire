<script setup lang="ts">
const { data: books } = await useFetch('/api/books')
</script>
<template><ul><li v-for="b in books" :key="b.id">{{ b.title }}</li></ul></template>
