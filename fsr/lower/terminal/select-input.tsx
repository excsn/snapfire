// ink-select-input 6.2.0, https://github.com/vadimdemedes/ink-select-input, `src/SelectInput.tsx`, `src/Indicator.tsx` and `src/Item.tsx`.
//
// MIT License
//
// Copyright (c) Vadym Demedes <vadimdemedes@hey.com> (github.com/vadimdemedes)
//
// Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
//
// The list starts over when its items' values change. Upstream compares them with `isDeepStrictEqual` and this compares their JSON.

import { useEffect, useState } from "react";
import type { ReactElement } from "react";
import { Box, Text, useInput } from "@snapfire/fsr/terminal/ink";
import figures from "@snapfire/fsr/terminal/symbols";

export type IndicatorProps = {
  readonly isSelected?: boolean;
};

export function Indicator({ isSelected = false }: IndicatorProps): ReactElement {
  return <Box marginRight={1}>{isSelected ? <Text color="blue">{figures.pointer}</Text> : <Text> </Text>}</Box>;
}

export type ItemProps = {
  readonly isSelected?: boolean;
  readonly label: string;
};

export function ItemComponent({ isSelected = false, label }: ItemProps): ReactElement {
  return <Text color={isSelected ? "blue" : undefined}>{label}</Text>;
}

export type Item<V> = {
  key?: string;
  label: string;
  value: V;
};

type Props<V> = {
  /** The items to list. `key` is `value` when an item gives none. */
  readonly items?: Array<Item<V>>;
  /** Whether the list hears the keys. On unless given false. */
  readonly isFocused?: boolean;
  /** The item selected at first, by its place in `items`. */
  readonly initialIndex?: number;
  /** How many items are shown at once. */
  readonly limit?: number;
  readonly indicatorComponent?: (props: IndicatorProps) => ReactElement;
  readonly itemComponent?: (props: ItemProps) => ReactElement;
  readonly onSelect?: (item: Item<V>) => void;
  readonly onHighlight?: (item: Item<V>) => void;
};

function rotated<T>(array: T[], steps: number): T[] {
  const length = array.length;
  if (length === 0) {
    return array;
  }
  const turned = ((steps % length) + length) % length;
  if (turned === 0) {
    return array;
  }
  return [...array.slice(-turned), ...array.slice(0, -turned)];
}

function SelectInput<V>({ items = [], isFocused = true, initialIndex = 0, indicatorComponent: IndicatorComponent = Indicator, itemComponent: Shown = ItemComponent, limit: customLimit, onSelect, onHighlight }: Props<V>): ReactElement {
  const hasLimit = typeof customLimit === "number" && items.length > customLimit;
  const limit = hasLimit ? Math.min(customLimit, items.length) : items.length;
  const lastIndex = limit - 1;
  const [rotateIndex, setRotateIndex] = useState(initialIndex > lastIndex ? lastIndex - initialIndex : 0);
  const [selectedIndex, setSelectedIndex] = useState(initialIndex ? (initialIndex > lastIndex ? lastIndex : initialIndex) : 0);
  const values = JSON.stringify(items.map((item) => item.value));
  const [seen, setSeen] = useState(values);

  useEffect(() => {
    if (seen !== values) {
      setRotateIndex(0);
      setSelectedIndex(0);
      setSeen(values);
    }
  }, [values]);

  useInput(
    (input, key) => {
      if (input === "k" || key.upArrow) {
        const last = (hasLimit ? limit : items.length) - 1;
        const atFirstIndex = selectedIndex === 0;
        const nextIndex = hasLimit ? selectedIndex : last;
        const nextRotateIndex = atFirstIndex ? rotateIndex + 1 : rotateIndex;
        const nextSelectedIndex = atFirstIndex ? nextIndex : selectedIndex - 1;
        setRotateIndex(nextRotateIndex);
        setSelectedIndex(nextSelectedIndex);
        const shown = hasLimit ? rotated(items, nextRotateIndex).slice(0, limit) : items;
        if (typeof onHighlight === "function") {
          onHighlight(shown[nextSelectedIndex]);
        }
      }

      if (input === "j" || key.downArrow) {
        const atLastIndex = selectedIndex === (hasLimit ? limit : items.length) - 1;
        const nextIndex = hasLimit ? selectedIndex : 0;
        const nextRotateIndex = atLastIndex ? rotateIndex - 1 : rotateIndex;
        const nextSelectedIndex = atLastIndex ? nextIndex : selectedIndex + 1;
        setRotateIndex(nextRotateIndex);
        setSelectedIndex(nextSelectedIndex);
        const shown = hasLimit ? rotated(items, nextRotateIndex).slice(0, limit) : items;
        if (typeof onHighlight === "function") {
          onHighlight(shown[nextSelectedIndex]);
        }
      }

      if (/^[1-9]$/.test(input)) {
        const targetIndex = Number.parseInt(input, 10) - 1;
        const visible = hasLimit ? rotated(items, rotateIndex).slice(0, limit) : items;
        if (targetIndex >= 0 && targetIndex < visible.length && typeof onSelect === "function") {
          onSelect(visible[targetIndex]);
        }
      }

      if (key.return) {
        const shown = hasLimit ? rotated(items, rotateIndex).slice(0, limit) : items;
        if (typeof onSelect === "function") {
          onSelect(shown[selectedIndex]);
        }
      }
    },
    { isActive: isFocused },
  );

  const shown = hasLimit ? rotated(items, rotateIndex).slice(0, limit) : items;

  return (
    <Box flexDirection="column">
      {shown.map((item, index) => {
        const isSelected = index === selectedIndex;
        return (
          <Box key={item.key ?? String(item.value)}>
            <IndicatorComponent isSelected={isSelected} />
            <Shown label={item.label} isSelected={isSelected} />
          </Box>
        );
      })}
    </Box>
  );
}

export default SelectInput;
