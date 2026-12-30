import { addName } from "./actions";

export default function Home() {
  return (
    <form action={addName}>
      <input name="name" required />
      <button type="submit">Add</button>
    </form>
  );
}
