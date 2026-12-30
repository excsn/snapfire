"use client";
import { useActionState } from "react";
import { signUp } from "./actions";

export function SignUp() {
  const [state, action, pending] = useActionState(signUp, { message: "" });
  return (
    <form action={action}>
      <input name="email" />
      <button disabled={pending}>Sign up</button>
      <p aria-live="polite">{state.message}</p>
    </form>
  );
}
