"use client";
import { useRef, type ComponentProps, type Ref } from "react";

function Field({ ref, ...rest }: ComponentProps<"input"> & { ref?: Ref<HTMLInputElement> }) {
  return <input ref={ref} {...rest} />;
}

export function Form() {
  const field = useRef<HTMLInputElement>(null);
  return <div><Field ref={field} name="q" /><button onClick={() => field.current?.focus()}>Focus</button></div>;
}
