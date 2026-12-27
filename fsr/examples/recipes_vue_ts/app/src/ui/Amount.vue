<script setup lang="ts">
import { inject } from "vue";

import { scaleKey } from "@src/ui/scale";
import styles from "./amount.module.css";

defineProps<{ quantity: number; unit: string }>();
const scale = inject(scaleKey, 1);
</script>

<template>
  <span :class="styles.quantity">{{ Math.round(quantity * scale * 100) / 100 }}{{ unit ? " " + unit : "" }}</span>
</template>
