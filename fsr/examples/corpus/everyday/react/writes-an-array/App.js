import { useState } from "react";

function sorted(words) {
  const next = words.slice();
  next[0] = next[0].toUpperCase();
  return next;
}

export default function App() {
  const [words, setWords] = useState(["b", "a"]);
  return <button onClick={() => setWords(sorted(words))}>{sorted(words).join(" ")}</button>;
}
