<script setup lang="ts">
import { ref } from "vue";

import AttributesLink from "@src/ui/AttributesLink.vue";

defineProps<{ on: boolean; off: boolean; file: string }>();

const toggles = ref(0);
</script>

<template>
  <div>
    <a id="vue-bare" :href="file" download>bare</a>
    <a id="vue-object" v-bind="{ href: file, 'aria-expanded': off, draggable: off, title: 'object' }">object</a>
    <AttributesLink id="vue-passed" :href="file" download :aria-expanded="off" :draggable="off">passed</AttributesLink>
    <button id="vue-button" type="button" popovertarget="vue-menu">menu</button>
    <div id="vue-menu" popover="auto" @toggle="toggles += 1">menu</div>
    <output id="vue-toggles">{{ toggles }}</output>
  </div>
</template>
