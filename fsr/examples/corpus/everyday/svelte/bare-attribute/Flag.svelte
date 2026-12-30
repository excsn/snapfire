<script>
  let { expanded = $bindable(false), plain = false } = $props();
</script>
<p>{expanded ? 'open' : 'shut'} {plain ? 'yes' : 'no'}</p>
