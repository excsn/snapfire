<script setup lang="ts">
const cart = useCartStore()
</script>
<template><button @click="cart.add('Dune')">{{ cart.count }}</button></template>
