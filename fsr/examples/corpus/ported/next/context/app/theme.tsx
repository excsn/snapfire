"use client";
import { createContext, use, useState } from "react";

type Theme = { theme: string; flip: () => void };
const ThemeContext = createContext<Theme | null>(null);

export function ThemeProvider({ children }: { children: React.ReactNode }) {
  const [theme, setTheme] = useState("light");
  return <ThemeContext value={{ theme, flip: () => setTheme((t) => (t === "light" ? "dark" : "light")) }}>{children}</ThemeContext>;
}

export function ThemeButton() {
  const held = use(ThemeContext);
  if (!held) throw new Error("ThemeProvider is missing");
  return <button onClick={held.flip}>{held.theme}</button>;
}
