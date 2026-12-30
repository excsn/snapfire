<script setup lang="ts">
const name = ref('Ada')
</script>
<template><NameField v-model="name" /><p>{{ name }}</p></template>
