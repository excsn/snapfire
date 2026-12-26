// ink-gradient 4.0.1, https://github.com/sindresorhus/ink-gradient, `source/index.tsx`, with the named gradients of gradient-string 3.0.0, https://github.com/bokub/gradient-string, `src/index.ts`.
//
// MIT License
//
// Copyright (c) Sindre Sorhus <sindresorhus@gmail.com> (https://sindresorhus.com)
// Copyright (c) 2017 Boris K - github.com/bokub
//
// Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
//
// Upstream gives each text among several children a transform of its own. This wraps what it is given in one, which colours every line the children draw. A colour is `#rgb`, `#rrggbb` or `rgb(r, g, b)`.

import type { ReactElement, ReactNode } from "react";
import { Transform } from "@snapfire/fsr/terminal/ink";
import { gradient, stripAnsi } from "@snapfire/fsr/terminal";

type Named = { colors: string[]; options: { interpolation?: string; hsvSpin?: string } };

const named: Record<GradientName, Named> = {
  atlas: { colors: ["#feac5e", "#c779d0", "#4bc0c8"], options: {} },
  cristal: { colors: ["#bdfff3", "#4ac29a"], options: {} },
  teen: { colors: ["#77a1d3", "#79cbca", "#e684ae"], options: {} },
  mind: { colors: ["#473b7b", "#3584a7", "#30d2be"], options: {} },
  morning: { colors: ["#ff5f6d", "#ffc371"], options: { interpolation: "hsv" } },
  vice: { colors: ["#5ee7df", "#b490ca"], options: { interpolation: "hsv" } },
  passion: { colors: ["#f43b47", "#453a94"], options: {} },
  fruit: { colors: ["#ff4e50", "#f9d423"], options: {} },
  instagram: { colors: ["#833ab4", "#fd1d1d", "#fcb045"], options: {} },
  retro: { colors: ["#3f51b1", "#5a55ae", "#7b5fac", "#8f6aae", "#a86aa4", "#cc6b8e", "#f18271", "#f3a469", "#f7c978"], options: {} },
  summer: { colors: ["#fdbb2d", "#22c1c3"], options: {} },
  rainbow: { colors: ["#ff0000", "#ff0100"], options: { interpolation: "hsv", hsvSpin: "long" } },
  pastel: { colors: ["#74ebd5", "#74ecd5"], options: { interpolation: "hsv", hsvSpin: "long" } },
};

export type GradientName = "cristal" | "teen" | "mind" | "morning" | "vice" | "passion" | "fruit" | "instagram" | "atlas" | "retro" | "summer" | "pastel" | "rainbow";

export type Props = {
  /** What is coloured. */
  readonly children?: ReactNode;
  /** A gradient by its name. Not given with `colors`. */
  readonly name?: GradientName;
  /** The colours the gradient runs between, two at least. Not given with `name`. */
  readonly colors?: string[];
};

function Gradient({ children, name, colors }: Props): ReactElement {
  if (name && colors) {
    throw new Error("The `name` and `colors` props are mutually exclusive");
  }
  if (!name && !colors) {
    throw new Error("Either `name` or `colors` prop must be provided");
  }
  const held: Named = name ? named[name] : { colors: colors ?? [], options: {} };
  return <Transform transform={(text) => gradient(stripAnsi(text), held.colors, held.options)}>{children}</Transform>;
}

export default Gradient;
