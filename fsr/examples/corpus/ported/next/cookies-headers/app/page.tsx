import { cookies, headers } from "next/headers";

export default async function Home() {
  const theme = (await cookies()).get("theme")?.value ?? "light";
  const agent = (await headers()).get("user-agent");
  return <p>{theme} {agent}</p>;
}
