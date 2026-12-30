<script setup lang="ts">
const { data: books, refresh } = await useFetch('/api/books')
</script>
<template><button @click="() => refresh()">Again</button><p>{{ books?.length }}</p></template>
