import { useId, useRef, useState } from "react";

function Field({ ref, ...rest }) {
  return <input ref={ref} {...rest} />;
}

export default function App() {
  const id = useId();
  const field = useRef(null);
  const [focused, setFocused] = useState("no");
  return (
    <label htmlFor={id}>
      Name
      <Field
        id={id}
        ref={(element) => {
          field.current = element;
          return () => {
            field.current = null;
          };
        }}
      />
      <button onClick={() => setFocused(field.current ? "yes" : "gone")}>{focused}</button>
    </label>
  );
}
