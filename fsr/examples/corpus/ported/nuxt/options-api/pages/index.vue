<script lang="ts">
export default defineComponent({
  data() { return { n: 0 } },
  computed: { twice(): number { return this.n * 2 } },
  methods: { up() { this.n++ } },
})
</script>
<template><button @click="up">{{ n }} {{ twice }}</button></template>
