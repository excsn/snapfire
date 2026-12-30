<script>
  import Card from './Card.svelte';
  let n = $state(1);
</script>

{#snippet row(name, count)}
  <li>{name} {count}</li>
{/snippet}

<Card title="Names">
  <ul>{@render row('Bo', n)}</ul>
  <button onclick={() => n++}>More</button>
  {#snippet footer(who)}<small>by {who}</small>{/snippet}
</Card>
