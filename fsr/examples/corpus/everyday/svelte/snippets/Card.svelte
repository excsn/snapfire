<script>
  let { title, children, footer } = $props();
</script>

<section>
  <h2>{title}</h2>
  {@render children()}
  {#if footer}{@render footer('Ada')}{/if}
</section>
