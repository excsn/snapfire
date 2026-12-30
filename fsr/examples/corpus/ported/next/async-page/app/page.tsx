import { allBooks } from "@/lib/db";

export default async function Home() {
  const books = await allBooks();
  return <ul>{books.map((b) => <li key={b.id}>{b.title}</li>)}</ul>;
}
