/** Apply an in-place edit to a piece of (store) state; the owner decides how to apply and persist it. */
export type Mut<T> = (fn: (v: T) => void) => void;
