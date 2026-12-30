"use client";
import { use } from "react";
import type { Book } from "@/lib/db";

export function List({ books }: { books: Promise<Book[]> }) {
  const shown = use(books);
  return <ul>{shown.map((b) => <li key={b.id}>{b.title}</li>)}</ul>;
}
