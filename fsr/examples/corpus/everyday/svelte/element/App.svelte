<script>
  let tag = $state('h2');
  let text = $state('Edit me');
</script>

<svelte:element this={tag} class="title">Hello</svelte:element>
<div contenteditable="true" bind:textContent={text}></div>
<p>{text}</p>
<button onclick={() => (tag = 'h3')}>Smaller</button>
