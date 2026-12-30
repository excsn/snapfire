import { createContext, use, useState } from "react";

const Tone = createContext("none");

function Show() {
  return <b>{use(Tone)}</b>;
}

export default function App() {
  const [tone, setTone] = useState("light");
  return (
    <>
      <Show />
      <Tone value={tone}>
        <Show />
        <Tone value="inner">
          <Show />
        </Tone>
        <button onClick={() => setTone("dark")}>Dark</button>
      </Tone>
    </>
  );
}
