export default async function Books() {
  await new Promise((r) => setTimeout(r, 10));
  return <h1>Books</h1>;
}
