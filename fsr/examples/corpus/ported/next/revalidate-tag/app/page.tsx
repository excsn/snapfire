import { again } from "./actions";

export default function Home() {
  return <form action={again}><button>Again</button></form>;
}
