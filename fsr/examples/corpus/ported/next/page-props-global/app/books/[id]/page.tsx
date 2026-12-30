export default async function BookPage(props: PageProps<"/books/[id]">) {
  const { id } = await props.params;
  return <h1>Book {id}</h1>;
}
