<script>
  let words = $state(['a', 'b']);
</script>

{#each 'hey' as letter, i}<b>{letter}{i}</b>{/each}
{#each new Set([1, 2]) as n}<i>{n}</i>{/each}
{#each new Map([['a', 1]]) as [key, value]}<i>{key}{value}</i>{/each}
{#each { length: 3 }, i}<u>{i}</u>{/each}
{#each undefined as never}{never}{:else}<p>none</p>{/each}
<button onclick={() => words.push('c')}>{#each words as word (word)}{word}{/each}</button>
