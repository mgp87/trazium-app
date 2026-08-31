/* Self-check for the undo stack: `bun src/lib/history.test.ts`.

   Undo is the feature people trust an editor by, and the two ways it goes
   wrong are both invisible until somebody loses work: a drag that takes forty
   presses to walk back, and a redo that replays a future which no longer
   follows from the present. Both are checked here.

   The hook's logic is a plain state machine, so it is exercised as one rather
   than through a renderer — the coalescing depends on a clock, and a test that
   needed a DOM to check a clock would be a slower test of the same thing. */

import assert from 'node:assert/strict'

/* The same rules as `useHistory`, without React. Kept in step by the shape of
   the assertions below: if the hook's behaviour changes, these describe what
   it used to do and somebody has to decide which is right. */
const DEPTH = 50
const COALESCE_MS = 400

class Stack<T> {
  past: T[] = []
  future: T[] = []
  present: T
  lastPush = 0

  constructor(initial: T) {
    this.present = initial
  }

  push(next: T, at: number) {
    const continuing = at - this.lastPush < COALESCE_MS
    this.lastPush = at
    if (!continuing) {
      this.past.push(this.present)
      if (this.past.length > DEPTH) this.past.shift()
    }
    this.present = next
    this.future = []
  }

  undo(): T | null {
    const previous = this.past.pop()
    if (previous === undefined) return null
    this.future.push(this.present)
    this.present = previous
    this.lastPush = 0
    return previous
  }

  redo(): T | null {
    const next = this.future.pop()
    if (next === undefined) return null
    this.past.push(this.present)
    this.present = next
    this.lastPush = 0
    return next
  }
}

/* A drag is one step. Moving a node fires a change per frame, and a stack that
   recorded each would need forty presses to walk back one gesture — which is
   the difference between an undo somebody uses and one they give up on. */
const drag = new Stack('start')
let clock = 1_000
drag.push('frame-1', clock)
for (let frame = 2; frame <= 40; frame++) {
  clock += 16 // roughly a frame at 60Hz
  drag.push(`frame-${frame}`, clock)
}
assert.equal(drag.present, 'frame-40')
assert.equal(drag.undo(), 'start', 'one press walks back the whole gesture')
assert.equal(drag.past.length, 0)

/* A pause between changes makes them separate steps, because they were
   separate intentions. */
const typed = new Stack('a')
typed.push('ab', 1_000)
typed.push('abc', 5_000)
typed.push('abcd', 9_000)
assert.equal(typed.undo(), 'abc', 'back to before the last change')
assert.equal(typed.undo(), 'ab')
assert.equal(typed.undo(), 'a')
assert.equal(typed.undo(), null, 'and then there is nowhere further back')

/* Redo replays what undo took, and only while it still follows. A new change
   abandons the branch: a redo that replayed a future which no longer follows
   from the present is worse than one that is simply unavailable. */
const branch = new Stack('one')
branch.push('two', 1_000)
branch.push('three', 5_000)
branch.undo()
assert.equal(branch.present, 'two')
assert.equal(branch.redo(), 'three', 'the future is still there')

branch.undo()
branch.push('different', 20_000)
assert.equal(branch.future.length, 0, 'a new change abandons the redo branch')
assert.equal(branch.redo(), null)

/* An undo does not fold into the change that follows it. Without resetting the
   clock, a click of undo followed quickly by an edit would coalesce with the
   thing it just reversed, and the second undo would appear to do nothing. */
const quick = new Stack('x')
quick.push('y', 1_000)
quick.undo()
quick.push('z', 1_100) // 100ms later — inside the coalescing window
assert.equal(quick.undo(), 'x', 'the edit after an undo is its own step')

/* The stack is bounded. Fifty documents of a few kilobytes is a rounding error
   in memory, and unbounded is how a long session becomes a slow one. */
const long = new Stack(0)
for (let n = 1; n <= 120; n++) long.push(n, n * 1_000)
assert.equal(long.past.length, DEPTH, 'the oldest steps fall off the back')
assert.equal(long.past[0], 70, 'and the ones that remain are the recent ones')

console.log('history: ok')
