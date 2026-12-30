import { useState } from "react";
import { createPortal } from "react-dom";

export default function App() {
  const [open, setOpen] = useState(false);
  return (
    <>
      <button onClick={() => setOpen(!open)}>Toggle</button>
      {open && createPortal(<p>Hello</p>, document.body)}
    </>
  );
}
