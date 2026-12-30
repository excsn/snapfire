import Image from "next/image";

export default function Home() {
  return <Image src="/a.png" alt="A" width={40} height={30} priority />;
}
