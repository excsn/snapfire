/** Sets a form control's value the way a user would, past React's own value tracking, so the `input` event that follows is seen as a change. */
export declare function setValue(el: HTMLElement, value: string): void;
type Target = Element | Document | Window;
/** What an event is made with: its init fields, plus `target`, properties set on the element before it is dispatched, as in `fireEvent.change(input, { target: { value } })`. */
export type EventInit = Record<string, unknown> & {
    target?: Record<string, unknown>;
};
/** Each event `fireEvent` names: the DOM type, its constructor, whether it bubbles and whether it can be cancelled. */
declare const TABLE: {
    readonly click: readonly ["click", "MouseEvent", true, true];
    readonly dblClick: readonly ["dblclick", "MouseEvent", true, true];
    readonly mouseDown: readonly ["mousedown", "MouseEvent", true, true];
    readonly mouseUp: readonly ["mouseup", "MouseEvent", true, true];
    readonly mouseMove: readonly ["mousemove", "MouseEvent", true, true];
    readonly mouseOver: readonly ["mouseover", "MouseEvent", true, true];
    readonly mouseOut: readonly ["mouseout", "MouseEvent", true, true];
    readonly mouseEnter: readonly ["mouseenter", "MouseEvent", false, false];
    readonly mouseLeave: readonly ["mouseleave", "MouseEvent", false, false];
    readonly contextMenu: readonly ["contextmenu", "MouseEvent", true, true];
    readonly pointerDown: readonly ["pointerdown", "PointerEvent", true, true];
    readonly pointerUp: readonly ["pointerup", "PointerEvent", true, true];
    readonly pointerMove: readonly ["pointermove", "PointerEvent", true, true];
    readonly pointerOver: readonly ["pointerover", "PointerEvent", true, true];
    readonly pointerOut: readonly ["pointerout", "PointerEvent", true, true];
    readonly pointerEnter: readonly ["pointerenter", "PointerEvent", false, false];
    readonly pointerLeave: readonly ["pointerleave", "PointerEvent", false, false];
    readonly pointerCancel: readonly ["pointercancel", "PointerEvent", true, false];
    readonly keyDown: readonly ["keydown", "KeyboardEvent", true, true];
    readonly keyUp: readonly ["keyup", "KeyboardEvent", true, true];
    readonly keyPress: readonly ["keypress", "KeyboardEvent", true, true];
    readonly focus: readonly ["focus", "FocusEvent", false, false];
    readonly blur: readonly ["blur", "FocusEvent", false, false];
    readonly focusIn: readonly ["focusin", "FocusEvent", true, false];
    readonly focusOut: readonly ["focusout", "FocusEvent", true, false];
    readonly input: readonly ["input", "InputEvent", true, false];
    readonly change: readonly ["change", "Event", true, false];
    readonly submit: readonly ["submit", "Event", true, true];
    readonly reset: readonly ["reset", "Event", true, true];
    readonly invalid: readonly ["invalid", "Event", false, true];
    readonly select: readonly ["select", "Event", true, false];
    readonly scroll: readonly ["scroll", "UIEvent", false, false];
    readonly wheel: readonly ["wheel", "WheelEvent", true, true];
    readonly touchStart: readonly ["touchstart", "TouchEvent", true, true];
    readonly touchEnd: readonly ["touchend", "TouchEvent", true, true];
    readonly touchMove: readonly ["touchmove", "TouchEvent", true, true];
    readonly touchCancel: readonly ["touchcancel", "TouchEvent", true, false];
    readonly dragStart: readonly ["dragstart", "DragEvent", true, true];
    readonly drag: readonly ["drag", "DragEvent", true, true];
    readonly dragEnd: readonly ["dragend", "DragEvent", true, false];
    readonly dragEnter: readonly ["dragenter", "DragEvent", true, true];
    readonly dragLeave: readonly ["dragleave", "DragEvent", true, false];
    readonly dragOver: readonly ["dragover", "DragEvent", true, true];
    readonly drop: readonly ["drop", "DragEvent", true, true];
    readonly copy: readonly ["copy", "ClipboardEvent", true, true];
    readonly cut: readonly ["cut", "ClipboardEvent", true, true];
    readonly paste: readonly ["paste", "ClipboardEvent", true, true];
    readonly load: readonly ["load", "Event", false, false];
    readonly error: readonly ["error", "Event", false, false];
    readonly animationStart: readonly ["animationstart", "AnimationEvent", true, false];
    readonly animationEnd: readonly ["animationend", "AnimationEvent", true, false];
    readonly transitionEnd: readonly ["transitionend", "TransitionEvent", true, true];
};
/** An event of the kind `name` names, ready to dispatch on `node`. */
export declare function createEvent(name: string, node: Target, init?: EventInit): Event;
type Fire = (node: Target, init?: EventInit | string) => Promise<boolean>;
export type FireEvent = ((node: Target, event: Event) => Promise<boolean>) & {
    [name in keyof typeof TABLE]: Fire;
};
/** Dispatches DOM events and settles the engine after each, so the assertion that follows sees the re-render. `change` also takes the new value as a string. A click runs a browser's default action: a checkbox toggles, a label clicks its control and a submit button submits its form. */
export declare const fireEvent: FireEvent;
// ---- userEvent ----
export interface UserOptions {
    /** Ignored: the harness clock moves only when a test moves it, so there is nothing to wait between keys. */
    delay?: number | null;
    /** Skips the hover a click begins with. */
    skipHover?: boolean;
    /** Ignored, since time never passes on its own. */
    advanceTimers?: (ms: number) => unknown;
}
export interface UserEvent {
    click(element: Element, options?: {
        skipHover?: boolean;
    }): Promise<void>;
    dblClick(element: Element): Promise<void>;
    tripleClick(element: Element): Promise<void>;
    hover(element: Element): Promise<void>;
    unhover(element: Element): Promise<void>;
    tab(options?: {
        shift?: boolean;
    }): Promise<void>;
    type(element: Element, text: string, options?: {
        skipClick?: boolean;
    }): Promise<void>;
    keyboard(text: string): Promise<void>;
    clear(element: Element): Promise<void>;
    selectOptions(element: Element, values: string | Element | (string | Element)[]): Promise<void>;
    deselectOptions(element: Element, values: string | Element | (string | Element)[]): Promise<void>;
    upload(element: Element, files: unknown | unknown[]): Promise<void>;
    paste(text: string): Promise<void>;
}
/** A user at the keyboard and the pointer. `userEvent.setup()` gives a session holding its own modifier keys and hover; the same methods are on `userEvent` itself. Every method settles before it resolves. */
export declare const userEvent: UserEvent & {
    setup(options?: UserOptions): UserEvent;
};
export { };
