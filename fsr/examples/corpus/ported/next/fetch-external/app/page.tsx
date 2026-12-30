type Post = { id: number; title: string };

export default async function Home() {
  const response = await fetch("https://api.example.com/posts", { next: { revalidate: 60 } });
  if (!response.ok) throw new Error("No posts");
  const posts: Post[] = await response.json();
  return <ul>{posts.map((p) => <li key={p.id}>{p.title}</li>)}</ul>;
}
