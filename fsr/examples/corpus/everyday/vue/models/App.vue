<script setup lang="ts">
import { ref, watch } from 'vue'
import NameField from './NameField.vue'

const name = ref('Ada')
const seen = ref(0)
watch(name, () => { seen.value++ })
</script>

<template>
  <NameField v-model="name" />
  <p>{{ name }} {{ seen }}</p>
  <button @click="name = 'Bo'">Bo</button>
</template>
