import type { Children } from "@snapfire/fsr/template";

export default function Layout({ children }: { children: Children }) {
  return (
    <div className="shell">
      <main className="content">{children}</main>
    </div>
  );
}
