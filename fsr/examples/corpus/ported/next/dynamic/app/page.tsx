import dynamic from "next/dynamic";

const Chart = dynamic(() => import("./chart"), { loading: () => <p>Loading</p> });

export default function Home() {
  return <Chart />;
}
