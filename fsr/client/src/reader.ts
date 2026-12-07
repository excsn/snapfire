import { decodeContributions, type Contribution } from "./store.js";
import { decodeValue, SfValue } from "./values.js";

export type SfNode =
  | { kind: "text"; text: string }
  | { kind: "raw"; html: string }
  | { kind: "seq"; children: SfNode[] }
  | {
      kind: "client";
      module: string;
      props: { [key: string]: SfValue };
      /** `props` as the server encoded them, which is what a props script holds and a server island hands back: decoding a double and encoding it again gives an integer, since JavaScript has one number type. Absent on a node no payload brought, whose `props` are encoded where they are written. */
      encoded?: unknown;
      /** The island's markup: what the server rendered when `rendered`, else the regions it offers the browser. */
      children: SfNode[];
      /** Whether the server rendered the island's markup, which the browser then hydrates rather than mounts. */
      rendered: boolean;
    }
  | { kind: "pending"; slot: number; fallback: SfNode }
  /** Content written at `target` rather than in place; `body` is the end of the body, `#name` the element a `Place` of that name writes. */
  | { kind: "placed"; target: string; children: SfNode[] }
  /** Where the content placed at `#name` goes, inside the element whose id is `name`. */
  | { kind: "outlet"; name: string };

export interface Segment {
  k: string;
  /** The fingerprint of what the segment rendered, its child segments elided. Two payloads agreeing on it agree on the DOM, whatever the key says. Absent for a deferred segment, which arrives as its own fill. */
  d?: string;
  /** The slot this segment fills in its parent; absent at the root. */
  n?: string;
  p?: number[];
  s?: number;
  c: Segment[];
  /** Slots of this segment the payload left unfilled and the browser keeps as they stand. */
  keep?: string[];
}

/** What a route says about the document; a field left out keeps what the document has. */
/** One head element as an `H` row carries it: its tag, its attributes in order and, for a tag that takes content, its text. */
export interface HeadRow {
  tag: string;
  attrs: [string, string][];
  children?: string;
}

export interface Head {
  title?: string;
  description?: string;
  /** Every head element the document carries under this row besides its script rows, which replaces the ones the document holds. */
  head?: HeadRow[];
  /** The attributes of each script row the route's `meta` declared, as the document's inert marker carries them. */
  scripts?: Record<string, string>[];
  /** The document's named theme, `<html data-sf-theme>`; null is the root theme. Absent when the application has no themes. */
  theme?: string | null;
  /** Light or dark, `<html data-sf-scheme>`; null leaves the attribute off. */
  scheme?: string | null;
  /** Whether the route forces its theme and the document kept it, `<html data-sf-theme-forced>`. */
  forced?: boolean;
}

export interface Payload {
  format: number;
  encoding: string;
  tree: SfNode;
  segments: Segment | null;
  /** The document's title and description, from the eager wave then from each resolution that set them, in order. */
  heads: Head[];
  /** What the route's segments seeded, one list per `T` row: the eager wave's, then each resolution's ahead of its `S` row, in order. */
  seeds: Contribution[][];
  /** The locale the response was rendered in, as the application spells it; null when the server has none. */
  locale: string | null;
  /** The locale's message table, a `D` row, sent when the request did not say it already holds it; null otherwise. */
  catalog: { [key: string]: string } | null;
  /** A module to load before this response's islands can mount, a mounted site's entry; null when the document's own entry covers them. */
  entry: string | null;
  /** Stylesheets this response needs beyond the document's own, a mounted site's; empty when it needs none, which is also what says to drop the ones a previous response added. */
  styles: string[];
  resolutions: { slot: number; node: SfNode }[];
}

/** One row of a payload, by its tag. */
export type Row =
  | { tag: "V"; format: number; encoding: string }
  | { tag: "N"; tree: SfNode }
  | { tag: "G"; segments: Segment }
  | { tag: "H"; head: Head }
  | { tag: "T"; contributions: Contribution[] }
  | { tag: "L"; locale: string }
  | { tag: "E"; entry: string }
  | { tag: "C"; styles: string[] }
  | { tag: "D"; catalog: { [key: string]: string } }
  | { tag: "S"; slot: number; node: SfNode; segments: Segment[] };

export function decodeNode(row: unknown): SfNode {
  const arr = row as unknown[];
  switch (arr[0]) {
    case "t":
      return { kind: "text", text: arr[1] as string };
    case "r":
      return { kind: "raw", html: arr[1] as string };
    case "q":
      return { kind: "seq", children: (arr[1] as unknown[]).map(decodeNode) };
    case "c": {
      const body = arr[1] as { [key: string]: unknown };
      return {
        kind: "client",
        module: body["m"] as string,
        props: decodeValue(body["p"]) as { [key: string]: SfValue },
        encoded: body["p"] ?? {},
        children: ((body["ch"] as unknown[]) ?? []).map(decodeNode),
        rendered: body["r"] === true,
      };
    }
    case "p":
      return { kind: "pending", slot: arr[1] as number, fallback: decodeNode(arr[2]) };
    case "l":
      return { kind: "placed", target: arr[1] as string, children: (arr[2] as unknown[]).map(decodeNode) };
    case "o":
      return { kind: "outlet", name: arr[1] as string };
    default:
      throw new Error(`unknown node row kind: ${arr[0]}`);
  }
}

/** Reads one row: its tag, a space, then its body. Throws on a tag the grammar lacks. */
export function parseRow(line: string): Row {
  const tag = line[0];
  switch (tag) {
    case "V": {
      const v = JSON.parse(line.slice(2));
      return { tag, format: v.fmt, encoding: v.enc };
    }
    case "N":
      return { tag, tree: decodeNode(JSON.parse(line.slice(2))) };
    case "G":
      return { tag, segments: JSON.parse(line.slice(2)) };
    case "H":
      return { tag, head: JSON.parse(line.slice(2)) };
    case "T":
      return { tag, contributions: decodeContributions(JSON.parse(line.slice(2))) };
    case "L":
      return { tag, locale: JSON.parse(line.slice(2)) as string };
    case "E":
      return { tag, entry: JSON.parse(line.slice(2)) as string };
    case "C":
      return { tag, styles: JSON.parse(line.slice(2)) as string[] };
    case "D":
      return { tag, catalog: JSON.parse(line.slice(2)) as { [key: string]: string } };
    case "S": {
      const gap = line.indexOf(" ", 2);
      const fill = JSON.parse(line.slice(gap + 1)) as { n: unknown; g?: Segment[] };
      return { tag, slot: Number(line.slice(2, gap)), node: decodeNode(fill.n), segments: fill.g ?? [] };
    }
    default:
      throw new Error(`unknown payload row tag: ${tag}`);
  }
}

/** Cuts text that arrives in pieces at newlines: empty lines skipped, an unterminated last line flushed when the pieces end. */
async function* cut(chunks: AsyncIterable<string>): AsyncGenerator<string> {
  let carry = "";
  for await (const chunk of chunks) {
    carry += chunk;
    let at = carry.indexOf("\n");
    while (at !== -1) {
      const line = carry.slice(0, at);
      carry = carry.slice(at + 1);
      if (line.length > 0) yield line;
      at = carry.indexOf("\n");
    }
  }
  if (carry.length > 0) yield carry;
}

async function* decoded(body: ReadableStream<Uint8Array>): AsyncGenerator<string> {
  const reader = body.getReader();
  const decoder = new TextDecoder();
  for (;;) {
    const { done, value } = await reader.read();
    const text = done ? decoder.decode() : decoder.decode(value, { stream: true });
    if (text.length > 0) yield text;
    if (done) return;
  }
}

/** The rows of a response body as they arrive: the byte stream decoded and cut at newlines, empty lines skipped, an unterminated last line flushed when the stream ends. A response without a body stream yields the whole text's rows at once. */
export async function* linesOf(res: Response): AsyncGenerator<string> {
  const body = res.body;
  if (!body) {
    for (const line of (await res.text()).split("\n")) {
      if (line.length > 0) yield line;
    }
    return;
  }
  yield* cut(decoded(body));
}

/** A response whose rows are read as they arrive. */
export interface Rows {
  status: number;
  ok: boolean;
  headers: { get(name: string): string | null };
  lines: AsyncGenerator<string>;
  /** Lets go of the body without reading the rest of it. */
  cancel(): void;
}

/** What a desktop window answers a body it carries with. */
interface Carried {
  status: number;
  ok: boolean;
  headers: { get(name: string): string | null };
  chunks: AsyncIterable<string>;
  cancel(): void;
}

/** Asks for `url` and answers once the response's status and headers are known, with its rows arriving as the body is written. A desktop window that serves the application over its own scheme answers a fetch with the whole body at once, so there the window carries the body itself. */
export async function rowsOf(url: string, headers: Record<string, string> = {}): Promise<Rows> {
  const carried = (globalThis as { __sfDesktop?: { stream?: (url: string, headers: Record<string, string>) => Promise<Carried> } }).__sfDesktop?.stream;
  if (carried) {
    const res = await carried(url, headers);
    return { status: res.status, ok: res.ok, headers: res.headers, lines: cut(res.chunks), cancel: () => res.cancel() };
  }
  const res = await fetch(url, { headers });
  return { status: res.status, ok: res.ok, headers: res.headers, lines: linesOf(res), cancel: () => void res.body?.cancel().catch(() => {}) };
}

/** Parses a complete wire response, whatever order its rows came in. Throws when no `N` row was present. */
export function parsePayload(text: string): Payload {
  let format = 0;
  let encoding = "";
  let tree: SfNode | null = null;
  let segments: Segment | null = null;
  const resolutions: { slot: number; node: SfNode }[] = [];
  const heads: Head[] = [];
  const seeds: Contribution[][] = [];
  let locale: string | null = null;
  let catalog: { [key: string]: string } | null = null;
  let entry: string | null = null;
  let styles: string[] = [];

  for (const line of text.split("\n")) {
    if (line.length === 0) continue;
    const row = parseRow(line);
    switch (row.tag) {
      case "V":
        format = row.format;
        encoding = row.encoding;
        break;
      case "N":
        tree = row.tree;
        break;
      case "G":
        segments = row.segments;
        break;
      case "H":
        heads.push(row.head);
        break;
      case "T":
        seeds.push(row.contributions);
        break;
      case "L":
        locale = row.locale;
        break;
      case "E":
        entry = row.entry;
        break;
      case "C":
        styles = row.styles;
        break;
      case "D":
        catalog = row.catalog;
        break;
      case "S":
        resolutions.push({ slot: row.slot, node: row.node });
        break;
    }
  }
  if (tree === null) throw new Error("payload has no N row");
  return { format, encoding, tree, segments, heads, seeds, locale, catalog, entry, styles, resolutions };
}
