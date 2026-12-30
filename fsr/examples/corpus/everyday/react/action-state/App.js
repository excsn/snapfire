import { useActionState } from "react";

export default function App() {
  const [said, act, pending] = useActionState(async (before, data) => before + data.get("word"), "start");
  return (
    <form action={act}>
      <input name="word" defaultValue="!" />
      <button disabled={pending}>Go</button>
      <p>{said}</p>
    </form>
  );
}
