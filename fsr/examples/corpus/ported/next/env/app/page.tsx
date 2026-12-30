export default function Home() {
  return <p>{process.env.NEXT_PUBLIC_SITE ?? "none"} {process.env.NODE_ENV}</p>;
}
