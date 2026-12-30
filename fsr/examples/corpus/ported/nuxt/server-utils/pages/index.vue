<script setup lang="ts">
const { data } = await useFetch('/api/books')
</script>
<template><p>{{ data?.length }} books</p></template>
