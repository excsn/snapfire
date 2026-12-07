import type { Children } from "@snapfire/fsr/template";

export default function Layout({ children, tally }: { children: Children; tally: Children }) {
  return (
    <div className="shell">
      <main className="content">
        {children}
        {tally}
      </main>
    </div>
  );
}
