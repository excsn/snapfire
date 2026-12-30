<script>
  let missing = $state();
  let nothing = $state(null);
</script>

<p title={missing} class={nothing}>[{missing}] [{nothing}] [{true}] [{0}]</p>
<button disabled={false} onclick={() => (missing = 'here')}>Set</button>
