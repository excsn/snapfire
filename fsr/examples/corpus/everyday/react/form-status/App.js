import { useState } from "react";
import { useFormStatus } from "react-dom";

function Submit() {
  const { pending } = useFormStatus();
  return <button disabled={pending}>{pending ? "Saving" : "Save"}</button>;
}

export default function App() {
  const [saved, setSaved] = useState("nothing");
  return (
    <form action={async (data) => setSaved(data.get("name"))}>
      <input name="name" defaultValue="Ada" />
      <Submit />
      <p>{saved}</p>
    </form>
  );
}
