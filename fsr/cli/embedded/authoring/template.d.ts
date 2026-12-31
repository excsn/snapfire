/**
 * The template dialect: what a page, layout or boundary under `routes/` is
 * written in. TSX that the build lowers and the server renders, typed here
 * without React, so an application that ships no React reads no React
 * declarations either. `Island`, `island`, `Link` and `Slot` are the same
 * placements `@snapfire/fsr/client/react` offers a React application; the
 * lowerer reads either import.
 */

/** What a template element is once lowered. Opaque: nothing reads it. */
export interface TemplateNode {
  readonly __sfTemplate: true;
}

/** What may sit between an element's tags. */
export type Children = TemplateNode | string | number | bigint | boolean | null | undefined | readonly Children[];

export type MountTiming = "load" | "visible" | "idle";
export type PrefetchTiming = "hover" | "viewport" | "none";

type Booleanish = boolean | "true" | "false";
type Handler<E = Event> = (event: E) => void;

/** CSS as a template writes it: React's property names, so `style={{ marginTop: 4 }}`. */
export type StyleValue = { [property: string]: string | number | null | undefined };

/** The attributes a button takes to open or close the popover whose `id` it names. */
export interface PopoverTargetAttributes {
  popoverTarget?: string;
  popoverTargetAction?: "show" | "hide" | "toggle";
}

/** The attributes every element takes. */
export interface Attributes {
  children?: Children;
  key?: string | number | bigint;
  id?: string;
  className?: string;
  style?: StyleValue;
  title?: string;
  lang?: string;
  dir?: "ltr" | "rtl" | "auto";
  hidden?: boolean;
  tabIndex?: number;
  role?: string;
  draggable?: Booleanish;
  contentEditable?: Booleanish | "inherit";
  spellCheck?: Booleanish;
  translate?: "yes" | "no";
  slot?: string;
  /** An element the browser shows above the page. Alone or `"auto"` it closes on Escape and on a press outside it. */
  popover?: "" | "auto" | "manual" | "hint" | boolean;
  dangerouslySetInnerHTML?: { __html: string };
  onClick?: Handler<MouseEvent>;
  onDoubleClick?: Handler<MouseEvent>;
  onMouseDown?: Handler<MouseEvent>;
  onMouseUp?: Handler<MouseEvent>;
  onMouseEnter?: Handler<MouseEvent>;
  onMouseLeave?: Handler<MouseEvent>;
  onMouseMove?: Handler<MouseEvent>;
  onPointerDown?: Handler<PointerEvent>;
  onPointerUp?: Handler<PointerEvent>;
  onKeyDown?: Handler<KeyboardEvent>;
  onKeyUp?: Handler<KeyboardEvent>;
  onKeyPress?: Handler<KeyboardEvent>;
  onFocus?: Handler<FocusEvent>;
  onBlur?: Handler<FocusEvent>;
  onInput?: Handler<Event>;
  onChange?: Handler<Event>;
  onSubmit?: Handler<Event>;
  onScroll?: Handler<Event>;
  onWheel?: Handler<WheelEvent>;
  onTouchStart?: Handler<TouchEvent>;
  onTouchEnd?: Handler<TouchEvent>;
  onTouchMove?: Handler<TouchEvent>;
  onToggle?: Handler<ToggleEvent>;
  onBeforeToggle?: Handler<ToggleEvent>;
  onLoad?: Handler<Event>;
  onError?: Handler<Event>;
  [aria: `aria-${string}`]: string | number | boolean | undefined;
  [data: `data-${string}`]: string | number | boolean | undefined;
}

export interface AnchorAttributes extends Attributes {
  href?: string;
  target?: "_self" | "_blank" | "_parent" | "_top" | (string & {});
  rel?: string;
  download?: string | boolean;
  hrefLang?: string;
  type?: string;
  referrerPolicy?: string;
}

export interface ImageAttributes extends Attributes {
  src?: string;
  srcSet?: string;
  sizes?: string;
  alt?: string;
  width?: number | string;
  height?: number | string;
  loading?: "eager" | "lazy";
  decoding?: "async" | "auto" | "sync";
  fetchPriority?: "high" | "low" | "auto";
  crossOrigin?: "anonymous" | "use-credentials" | "";
  referrerPolicy?: string;
  /** Keeps an `<img>` of an imported asset out of the `Picture` rewrite: the hashed original is served as it is. Stripped from the markup. */
  "data-sf-raw"?: boolean;
}

export interface InputAttributes extends Attributes, PopoverTargetAttributes {
  type?: string;
  name?: string;
  value?: string | number | readonly string[];
  defaultValue?: string | number | readonly string[];
  checked?: boolean;
  defaultChecked?: boolean;
  placeholder?: string;
  disabled?: boolean;
  readOnly?: boolean;
  required?: boolean;
  autoComplete?: string;
  autoFocus?: boolean;
  min?: number | string;
  max?: number | string;
  step?: number | string;
  minLength?: number;
  maxLength?: number;
  pattern?: string;
  multiple?: boolean;
  accept?: string;
  list?: string;
  form?: string;
  inputMode?: "none" | "text" | "tel" | "url" | "email" | "numeric" | "decimal" | "search";
  size?: number;
}

export interface ButtonAttributes extends Attributes, PopoverTargetAttributes {
  type?: "submit" | "reset" | "button";
  name?: string;
  value?: string | number;
  disabled?: boolean;
  form?: string;
  formAction?: string;
  formMethod?: string;
  autoFocus?: boolean;
}

export interface FormAttributes extends Attributes {
  action?: string;
  method?: "get" | "post" | "dialog" | (string & {});
  encType?: string;
  target?: string;
  autoComplete?: "on" | "off";
  noValidate?: boolean;
  acceptCharset?: string;
  name?: string;
}

export interface LabelAttributes extends Attributes {
  htmlFor?: string;
  form?: string;
}

export interface SelectAttributes extends Attributes {
  name?: string;
  value?: string | number | readonly string[];
  defaultValue?: string | number | readonly string[];
  disabled?: boolean;
  required?: boolean;
  multiple?: boolean;
  size?: number;
  autoComplete?: string;
  autoFocus?: boolean;
  form?: string;
}

export interface OptionAttributes extends Attributes {
  value?: string | number | readonly string[];
  label?: string;
  selected?: boolean;
  disabled?: boolean;
}

export interface OptionGroupAttributes extends Attributes {
  label?: string;
  disabled?: boolean;
}

export interface TextAreaAttributes extends Attributes {
  name?: string;
  value?: string | number | readonly string[];
  defaultValue?: string | number | readonly string[];
  placeholder?: string;
  rows?: number;
  cols?: number;
  disabled?: boolean;
  readOnly?: boolean;
  required?: boolean;
  minLength?: number;
  maxLength?: number;
  wrap?: string;
  autoComplete?: string;
  autoFocus?: boolean;
  form?: string;
}

export interface TableCellAttributes extends Attributes {
  colSpan?: number;
  rowSpan?: number;
  headers?: string;
  scope?: string;
  abbr?: string;
}

export interface TableColAttributes extends Attributes {
  span?: number;
}

export interface ListAttributes extends Attributes {
  start?: number;
  reversed?: boolean;
  type?: "1" | "a" | "A" | "i" | "I";
}

export interface ListItemAttributes extends Attributes {
  value?: number;
}

export interface TimeAttributes extends Attributes {
  dateTime?: string;
}

export interface QuoteAttributes extends Attributes {
  cite?: string;
}

export interface DetailsAttributes extends Attributes {
  open?: boolean;
  name?: string;
}

export interface DialogAttributes extends Attributes {
  open?: boolean;
}

export interface ProgressAttributes extends Attributes {
  value?: number | string;
  max?: number | string;
}

export interface MeterAttributes extends Attributes {
  value?: number | string;
  min?: number | string;
  max?: number | string;
  low?: number | string;
  high?: number | string;
  optimum?: number | string;
}

export interface IframeAttributes extends Attributes {
  src?: string;
  srcDoc?: string;
  name?: string;
  width?: number | string;
  height?: number | string;
  allow?: string;
  allowFullScreen?: boolean;
  sandbox?: string;
  loading?: "eager" | "lazy";
  referrerPolicy?: string;
}

export interface MediaAttributes extends Attributes {
  src?: string;
  autoPlay?: boolean;
  controls?: boolean;
  loop?: boolean;
  muted?: boolean;
  playsInline?: boolean;
  poster?: string;
  preload?: "none" | "metadata" | "auto" | "";
  width?: number | string;
  height?: number | string;
  crossOrigin?: "anonymous" | "use-credentials" | "";
}

export interface SourceAttributes extends Attributes {
  src?: string;
  srcSet?: string;
  sizes?: string;
  type?: string;
  media?: string;
}

export interface CanvasAttributes extends Attributes {
  width?: number | string;
  height?: number | string;
}

export interface ScriptAttributes extends Attributes {
  src?: string;
  type?: string;
  async?: boolean;
  defer?: boolean;
  noModule?: boolean;
  crossOrigin?: string;
  integrity?: string;
  nonce?: string;
}

export interface LinkElementAttributes extends Attributes {
  href?: string;
  rel?: string;
  type?: string;
  as?: string;
  media?: string;
  sizes?: string;
  hrefLang?: string;
  crossOrigin?: string;
  integrity?: string;
}

export interface MetaAttributes extends Attributes {
  name?: string;
  content?: string;
  charSet?: string;
  httpEquiv?: string;
  property?: string;
}

/**
 * What an attribute the dialect does not declare may hold. TypeScript checks
 * every attribute of the element against it, `children` and `style` included,
 * so it is as wide as those two need. It refuses an array of objects and an
 * object that holds an object. An array of scalars and a flat object still
 * pass the typecheck. Under React they are written the way React writes them;
 * in markup nothing hydrates they are refused at render.
 */
export type LooseAttribute = Children | StyleValue | { __html: string } | Handler<never>;

/** SVG as a template writes it: React's camel-cased spellings, which the renderer prints in SVG's own. Any attribute name goes, since SVG has hundreds. */
export interface SvgAttributes extends Attributes {
  [attribute: string]: LooseAttribute;
}

/** A custom element's attributes are its own; the dialect checks the ones every element has and holds the rest to `LooseAttribute`. */
export interface CustomElementAttributes extends Attributes {
  [attribute: string]: LooseAttribute;
}

export interface TemplateAttributes extends Attributes {
  shadowrootmode?: "open" | "closed";
  shadowrootdelegatesfocus?: boolean;
  shadowrootclonable?: boolean;
  shadowrootserializable?: boolean;
}

/** The custom elements with a template under `elements/`, each typed with its template's props. The build's `generated/elements.d.ts` fills it in. */
export interface ElementTemplates {}

/** The elements a template may write. A tag not listed here is a typo the checker catches, unless it carries a hyphen, which makes it a custom element the browser defines. */
export interface Intrinsic {
  [custom: `${string}-${string}`]: CustomElementAttributes;
  a: AnchorAttributes;
  abbr: Attributes;
  address: Attributes;
  article: Attributes;
  aside: Attributes;
  audio: MediaAttributes;
  b: Attributes;
  bdi: Attributes;
  bdo: Attributes;
  blockquote: QuoteAttributes;
  br: Attributes;
  button: ButtonAttributes;
  canvas: CanvasAttributes;
  caption: Attributes;
  cite: Attributes;
  code: Attributes;
  col: TableColAttributes;
  colgroup: TableColAttributes;
  data: Attributes & { value?: string | number };
  datalist: Attributes;
  dd: Attributes;
  del: QuoteAttributes & { dateTime?: string };
  details: DetailsAttributes;
  dfn: Attributes;
  dialog: DialogAttributes;
  div: Attributes;
  dl: Attributes;
  dt: Attributes;
  em: Attributes;
  fieldset: Attributes & { disabled?: boolean; form?: string; name?: string };
  figcaption: Attributes;
  figure: Attributes;
  footer: Attributes;
  form: FormAttributes;
  h1: Attributes;
  h2: Attributes;
  h3: Attributes;
  h4: Attributes;
  h5: Attributes;
  h6: Attributes;
  header: Attributes;
  hgroup: Attributes;
  hr: Attributes;
  i: Attributes;
  iframe: IframeAttributes;
  img: ImageAttributes;
  input: InputAttributes;
  ins: QuoteAttributes & { dateTime?: string };
  kbd: Attributes;
  label: LabelAttributes;
  legend: Attributes;
  li: ListItemAttributes;
  link: LinkElementAttributes;
  main: Attributes;
  mark: Attributes;
  menu: Attributes;
  meta: MetaAttributes;
  meter: MeterAttributes;
  nav: Attributes;
  noscript: Attributes;
  object: Attributes & { data?: string; type?: string; name?: string; width?: number | string; height?: number | string };
  ol: ListAttributes;
  optgroup: OptionGroupAttributes;
  option: OptionAttributes;
  output: Attributes & { htmlFor?: string; form?: string; name?: string };
  p: Attributes;
  picture: Attributes;
  pre: Attributes;
  progress: ProgressAttributes;
  q: QuoteAttributes;
  s: Attributes;
  samp: Attributes;
  script: ScriptAttributes;
  search: Attributes;
  section: Attributes;
  select: SelectAttributes;
  slot: Attributes & { name?: string };
  small: Attributes;
  source: SourceAttributes;
  span: Attributes;
  strong: Attributes;
  style: Attributes & { media?: string; nonce?: string };
  sub: Attributes;
  summary: Attributes;
  sup: Attributes;
  table: Attributes;
  tbody: Attributes;
  td: TableCellAttributes;
  template: TemplateAttributes;
  textarea: TextAreaAttributes;
  tfoot: Attributes;
  th: TableCellAttributes;
  thead: Attributes;
  time: TimeAttributes;
  tr: Attributes;
  track: Attributes & { src?: string; kind?: string; srcLang?: string; label?: string; default?: boolean };
  u: Attributes;
  ul: Attributes;
  var: Attributes;
  video: MediaAttributes;
  wbr: Attributes;
  svg: SvgAttributes;
  path: SvgAttributes;
  circle: SvgAttributes;
  ellipse: SvgAttributes;
  line: SvgAttributes;
  polyline: SvgAttributes;
  polygon: SvgAttributes;
  rect: SvgAttributes;
  g: SvgAttributes;
  defs: SvgAttributes;
  use: SvgAttributes;
  symbol: SvgAttributes;
  text: SvgAttributes;
  tspan: SvgAttributes;
  title: SvgAttributes;
  desc: SvgAttributes;
  clipPath: SvgAttributes;
  mask: SvgAttributes;
  pattern: SvgAttributes;
  marker: SvgAttributes;
  linearGradient: SvgAttributes;
  radialGradient: SvgAttributes;
  stop: SvgAttributes;
  filter: SvgAttributes;
  image: SvgAttributes;
  foreignObject: SvgAttributes;
}

/** A component a template renders: a function of its props. */
export type Component<P = {}> = (props: P) => TemplateNode | null;

export interface IslandProps {
  /** When the island hydrates: immediately, when scrolled into view or when the main thread is idle. Defaults to the registry's timing, else "load". */
  when?: MountTiming;
  /** `server`: the island's events round-trip to the server, which re-renders it; no root is mounted. `browser` is the default written out. */
  mode?: "browser" | "server";
  /** The module that defines the custom element inside, imported at the island's timing rather than at load. The child is then an element, its markup written by the server, with nothing mounted over it. Not combinable with `mode`. */
  define?: string;
  children?: Children;
}

/** Places its one child component as an island of its own, mounted in the browser at the timing asked for. Lowered by the build. */
export function Island(props: IslandProps): TemplateNode;

export interface MountProps {
  /** The island's module id, `file#export`, which the registry's entry mounts with its own framework. */
  module: string;
  props?: Record<string, unknown>;
  when?: MountTiming;
}

/** An island placed by module id rather than by component, for a tree holding an island another framework mounts. The server writes its empty region and the browser mounts it. Lowered by the build. */
export function Mount(props: MountProps): TemplateNode;

/** `component` as an island with a fixed timing, for a page to place like any component: `const Seen = island(Feedback, { when: "visible" })`. */
export function island<P extends object>(component: Component<P>, options?: { when?: MountTiming; mode?: "browser" | "server" }): Component<P>;

export interface SlotProps {
  /** The slot's name: a `slots/<name>` directory beside the layout or the slot a `page.<name>.tsx` under it renders into. */
  name: string;
  /** What the slot shows while nothing fills it. Rendered by the server, lowered by the build. */
  children?: Children;
}

/** A layout's named slot, where the parallel segment of that name renders. */
export function Slot(props: SlotProps): TemplateNode;

export interface LinkProps extends AnchorAttributes {
  /** Always the document's rendering of the target, never an intercept into a slot. */
  full?: boolean;
  /** Renders the target into this slot of the nearest live layout that declares it, whether or not the server would intercept from here. */
  into?: string;
  /** Whether the navigator fetches the target ahead of a click. */
  prefetch?: PrefetchTiming;
  /** Leaves the click to the browser: a full document load. */
  native?: boolean;
  /** Whether a segment whose key changed but whose module did not is morphed in place, keeping the islands its new markup places again, rather than replaced. Left out, the navigator keeps them when only the query changes. */
  keep?: boolean;
  /** When the link is marked `aria-current`: `"exact"`, the default, on the page its `href` names; `"prefix"` on that page and anything under it; `"none"` never. An `href` carrying a query or a fragment never matches. */
  match?: "exact" | "prefix" | "none";
  /** Which path the mark is judged against: `"url"`, the default, the address bar; `"document"`, the page beneath an open intercept. The two differ only while an intercept is open. */
  current?: "url" | "document";
}

/** An `<a>` the navigator reads: `full`, `into`, `prefetch`, `native` and `keep` ride as `data-sf-*` attributes. `match` and `current` decide its `aria-current`. */
export function Link(props: LinkProps): TemplateNode;

/** An imported image, as the bundle binds it: the hashed original's URL and the size read from its header. */
export interface ImageAsset {
  src: string;
  width: number;
  height: number;
  /** An APNG, which is served as it is. */
  animated?: boolean;
  /** The `<source>` rows the build derived, present on the server where a `meta` preloads one of them and absent in the browser. */
  sources?: { type: string; srcset: string }[];
}

export interface PictureProps extends Omit<ImageAttributes, "src"> {
  /** An imported image, or a string: a URL as written, or the value a named source's template takes. */
  src: ImageAsset | string;
  /** The `[images.sources]` entry a string `src` goes through. */
  source?: string;
  /** The largest contentful image: loaded eagerly at high priority and preloaded by the server. */
  priority?: boolean;
  /** The widths to offer instead of the policy's; never upscaled past the image's own. */
  widths?: number[];
  /** The quality the build encodes this image at, which changes the bytes and never the markup. */
  quality?: number | { avif?: number; webp?: number };
}

/** A `<picture>` with a `<source>` per format and the hashed original as its `<img>`, width and height filled from the file; an `<img>` alone for an image served as it is or a string `src`. Lowered by the build. */
export function Picture(props: PictureProps): TemplateNode;

/** A video hosted elsewhere, shown as a still with a play button until the visitor plays it. */
export interface EmbedProps {
  provider: "youtube" | "vimeo";
  id: string;
  /** Names the video on the placeholder and to a screen reader, and titles the player. */
  title: string;
  className?: string;
}

/** A 16:9 placeholder the server renders, the provider's still or the application's own under `[media] embed_stills = "local"`, swapped for the player on a click. Lowered by the build. */
export function Embed(props: EmbedProps): TemplateNode;

/** A place content can be written to from elsewhere on the page, such as a Vue `<Teleport to="#name">`. */
export interface PlaceProps {
  /** The place's name and the element's id. Letters, digits, `-` and `_`. */
  name: string;
  /** The tag, `div` unless given. */
  as?: string;
  className?: string;
  [attribute: string]: unknown;
}

/** `<div id="name">` (or the `as` tag) holding what is placed at `#name`, which the server writes inside it. Declared in the shell, a layout, a page or a component an island renders. Lowered by the build. */
export function Place(props: PlaceProps): TemplateNode;

/** A value a template provides to every component it renders inline, read with `use`. Lowered by the build: the server resolves it whole, so nothing reads it in the browser. An island is a root of its own and reads the default. */
export interface Context<T> {
  /** Provides `value` to the components rendered inside it, in place of the default: `<Theme value="dark">`. */
  (props: { value: T; children?: Children }): TemplateNode;
  readonly __sfContext: T;
  /** The same provider, as `<Theme.Provider value="dark">`. */
  Provider: Component<{ value: T; children?: Children }>;
}

/** A context whose value is `defaultValue` wherever no `Provider` encloses the read. Declared at module level. */
export function createContext<T>(defaultValue: T): Context<T>;

/** The value the nearest enclosing `Provider` of `context` gives, else its default. A template has no hooks, so it may be called anywhere in one. */
export function use<T>(context: Context<T>): T;
