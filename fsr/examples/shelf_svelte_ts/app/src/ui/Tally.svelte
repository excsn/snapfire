<script>
  import { useStore } from "@snapfire/fsr/client/svelte";
  import { doneCount } from "@src/store";
  import styles from "./tally.module.css";

  export let done;
  export let total;
  const count = useStore(doneCount, done);
  $: left = total - $count;
</script>

<p class={styles.tally}><strong class="done">{$count}</strong> finished, <span class="left">{left}</span> to go</p>
