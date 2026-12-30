export type Book = { id: number; title: string };
const books: Book[] = [{ id: 1, title: "Dune" }, { id: 2, title: "Emma" }];
export async function allBooks(): Promise<Book[]> { return books; }
export async function oneBook(id: number): Promise<Book | undefined> { return books.find((b) => b.id === id); }
