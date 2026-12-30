<script setup lang="ts">
const route = useRoute()
const { data: book, error } = await useFetch(() => `/api/books/${route.params.id}`)
if (error.value || !book.value) {
  throw createError({ statusCode: 404, statusMessage: 'Book not found', fatal: true })
}
</script>
<template><h1>{{ book!.title }}</h1></template>
