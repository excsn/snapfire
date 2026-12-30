<script setup lang="ts">
const title = ref('')
const said = ref('')
async function save() {
  const answer = await $fetch('/api/books', { method: 'POST', body: { title: title.value } })
  said.value = answer.title
}
</script>
<template><form @submit.prevent="save"><input v-model="title"><button>Save</button><p>{{ said }}</p></form></template>
