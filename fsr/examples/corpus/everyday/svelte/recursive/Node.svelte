<script>
  import Node from './Node.svelte';
  let { name, kids = [] } = $props();
</script>
<li>{name}{#if kids.length}<ul>{#each kids as kid}<Node {...kid} />{/each}</ul>{/if}</li>
