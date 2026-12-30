"use client";
import { useEffect, useState } from "react";

type Book = { id: number; title: string };

export function Books() {
  const [books, setBooks] = useState<Book[]>([]);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    fetch("/api/books").then((r) => r.json()).then((b: Book[]) => { if (live) setBooks(b); }).catch((e: Error) => setError(e.message));
    return () => { live = false; };
  }, []);
  return error ? <p>{error}</p> : <ul>{books.map((b) => <li key={b.id}>{b.title}</li>)}</ul>;
}
