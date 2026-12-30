<script setup lang="ts">
const route = useRoute()
const { data: book } = await useFetch(`/api/books/${route.params.id}`)
</script>
<template><h1>{{ book?.title }} {{ route.params.id }}</h1></template>
