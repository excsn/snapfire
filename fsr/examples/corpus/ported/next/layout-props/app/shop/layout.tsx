import type { ReactNode } from "react";
import Link from "next/link";

export default async function ShopLayout({ children }: { children: ReactNode }) {
  return <section><Link href="/shop" prefetch={false}>Shop</Link>{children}</section>;
}
