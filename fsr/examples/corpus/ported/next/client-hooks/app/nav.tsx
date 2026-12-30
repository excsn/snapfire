"use client";
import Link from "next/link";
import { usePathname, useRouter, useSearchParams } from "next/navigation";

export function Nav() {
  const path = usePathname();
  const router = useRouter();
  const search = useSearchParams();
  return (
    <nav>
      <Link href="/" className={path === "/" ? "on" : ""}>Home</Link>
      <button onClick={() => router.push(`/?q=${search.get("q") ?? "a"}`)}>Go</button>
      <button onClick={() => router.refresh()}>Again</button>
    </nav>
  );
}
