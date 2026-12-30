"use client";

export default function Error({ error, reset }: { error: Error & { digest?: string }; reset: () => void }) {
  return <div><p>{error.message}</p><button onClick={() => reset()}>Again</button></div>;
}
