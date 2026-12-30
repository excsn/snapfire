<script setup lang="ts">
const { data: book } = await useFetch('/api/book')
useSeoMeta({ title: () => book.value?.title })
</script>
<template><h1>{{ book?.title }}</h1></template>
