// ink-link 4.1.0, https://github.com/sindresorhus/ink-link, `source/index.tsx`.
//
// MIT License
//
// Copyright (c) Sindre Sorhus <sindresorhus@gmail.com> (https://sindresorhus.com)
//
// Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.

import type { ReactElement, ReactNode } from "react";
import { Text, Transform } from "@snapfire/fsr/terminal/ink";
import { terminalLink } from "@snapfire/fsr/terminal";

export type Props = {
  readonly children?: ReactNode;
  /** The address the text links to. */
  readonly url: string;
  /** Whether the address is written after the text where the terminal draws no links. On unless given false. */
  readonly fallback?: boolean;
};

function Link({ children, url, fallback = true }: Props): ReactElement {
  return (
    <Transform transform={(text) => terminalLink(text, url, { fallback })}>
      <Text>{children}</Text>
    </Transform>
  );
}

export default Link;
