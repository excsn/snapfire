<script>
  import { Spring, Tween, spring, tweened } from "svelte/motion";
  const a = new Spring(5); const b = new Tween(6); const c = spring(7); const d = tweened(8, { duration: 100 });
</script>
<p>{a.current} {b.current} {$c} {$d} s{a.stiffness}</p>
