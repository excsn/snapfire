import { Suspense } from "react";
import { allBooks } from "@/lib/db";
import { List } from "./list";

export default function Home() {
  const books = allBooks();
  return <Suspense fallback={<p>Loading</p>}><List books={books} /></Suspense>;
}
