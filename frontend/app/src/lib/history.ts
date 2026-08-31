import { useCallback, useMemo, useRef, useState } from 'react'

/* Undo, for a document rather than for a text field.

   Every editor is judged on this within about a minute of somebody using it,
   which is why the backlog deferring it as "advanced" was the wrong call: undo
   is not a power-user feature, it is the thing that makes a person willing to
   try something.

   Two decisions worth stating.

   **Whole documents, not diffs.** A workflow definition is a few kilobytes.
   Keeping fifty of them costs less memory than the graph on screen, and it
   removes the entire class of bug where a diff applies to a document it was
   not computed against — which is the class that eats somebody's afternoon.

   **Dragging is one step, not two hundred.** Moving a node fires a change per
   frame, and an undo stack that recorded each one would need forty presses to
   walk back one gesture. Consecutive changes within a moment collapse into
   the last of them, so an undo undoes the drag rather than a pixel of it. */

/** How many steps back a person can go. Fifty is more than anybody uses in
    one sitting and a rounding error in memory at this document size. */
const DEPTH = 50

/** Changes closer together than this are one gesture. */
const COALESCE_MS = 400

export interface History<T> {
  /** Record a new state. Call after the change, with the result. */
  push: (next: T) => void
  /** Replace the present without adding a step — for a load, or a save. */
  reset: (next: T) => void
  undo: () => T | null
  redo: () => T | null
  canUndo: boolean
  canRedo: boolean
}

export function useHistory<T>(initial: T): History<T> {
  const past = useRef<T[]>([])
  const future = useRef<T[]>([])
  const present = useRef<T>(initial)
  const lastPush = useRef(0)
  /* State only so the buttons can enable and disable; the stacks themselves
     live in refs because nothing renders from them. */
  const [depth, setDepth] = useState({ back: 0, forward: 0 })

  const sync = useCallback(() => {
    setDepth({ back: past.current.length, forward: future.current.length })
  }, [])

  const push = useCallback(
    (next: T) => {
      const now = Date.now()
      const continuing = now - lastPush.current < COALESCE_MS
      lastPush.current = now

      /* A gesture in progress replaces its own last state rather than adding
         another. The first change of the gesture already pushed the state
         before it, which is what undo returns to. */
      if (!continuing) {
        past.current.push(present.current)
        if (past.current.length > DEPTH) past.current.shift()
      }

      present.current = next
      /* A new change abandons the redo branch. Keeping it would mean redo
         sometimes replays a future that no longer follows from the present,
         which is worse than not offering it. */
      future.current = []
      sync()
    },
    [sync],
  )

  const reset = useCallback(
    (next: T) => {
      present.current = next
      past.current = []
      future.current = []
      lastPush.current = 0
      sync()
    },
    [sync],
  )

  const undo = useCallback(() => {
    const previous = past.current.pop()
    if (previous === undefined) return null
    future.current.push(present.current)
    present.current = previous
    /* A gesture cannot continue across an undo: the next change starts its
       own step, or undo would fold into the thing it just reversed. */
    lastPush.current = 0
    sync()
    return previous
  }, [sync])

  const redo = useCallback(() => {
    const next = future.current.pop()
    if (next === undefined) return null
    past.current.push(present.current)
    present.current = next
    lastPush.current = 0
    sync()
    return next
  }, [sync])

  /* One object, memoised, so a caller can put `history` in a dependency array
     and mean it. Returning a fresh literal each render would make every
     callback that touches this change identity every render, and the ones
     with empty dependency arrays would quietly keep the first version
     forever — which is how undo becomes a button that does nothing. */
  return useMemo(
    () => ({
      push,
      reset,
      undo,
      redo,
      canUndo: depth.back > 0,
      canRedo: depth.forward > 0,
    }),
    [push, reset, undo, redo, depth],
  )
}
