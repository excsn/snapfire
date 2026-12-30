import { startTransition, useOptimistic } from "react";

function Button({ children }) {
  const [pending, setPending] = useOptimistic(false);
  return (
    <button disabled={pending} onClick={() => startTransition(async () => setPending(true))}>
      {pending ? "Wait" : children}
    </button>
  );
}

export default function App() {
  return <Button>Go</Button>;
}
