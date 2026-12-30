import { setTheme } from "./actions";

export default function Home() {
  return <form action={setTheme}><button name="theme" value="dark">Dark</button></form>;
}
