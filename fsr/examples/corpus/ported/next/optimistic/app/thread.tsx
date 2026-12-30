"use client";
import { useOptimistic, useState, startTransition } from "react";
import { send } from "./actions";

type Message = { text: string; sending?: boolean };

export function Thread() {
  const [messages, setMessages] = useState<Message[]>([]);
  const [shown, addShown] = useOptimistic(messages, (now: Message[], text: string) => [...now, { text, sending: true }]);
  function submit(formData: FormData) {
    const text = String(formData.get("text"));
    startTransition(async () => {
      addShown(text);
      const sent = await send(text);
      setMessages((now) => [...now, { text: sent }]);
    });
  }
  return (
    <form action={submit}>
      <ul>{shown.map((m, i) => <li key={i}>{m.text}{m.sending ? " (sending)" : ""}</li>)}</ul>
      <input name="text" />
      <button>Send</button>
    </form>
  );
}
