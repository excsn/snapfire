<script setup lang="ts">
import type { Book } from '~/types'
const { data: books, error } = await useFetch<Book[]>('/api/books')
</script>
<template><p v-if="error">{{ error.message }}</p><ul v-else><li v-for="b in books" :key="b.id">{{ b.title }}</li></ul></template>
