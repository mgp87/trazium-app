import { useEffect, useState } from 'react'

/**
 * True below the `lg` breakpoint.
 *
 * Used where a component has to behave differently on a phone rather than just
 * look different — a canvas that must stop swallowing page scroll, a list whose
 * rows change height. Anything purely visual belongs in CSS.
 *
 * Starts `false` so the server and the first client render agree; the effect
 * corrects it before paint.
 */
export function useNarrow(query = '(max-width: 1023px)'): boolean {
  const [narrow, setNarrow] = useState(false)
  useEffect(() => {
    const mq = window.matchMedia(query)
    const read = () => setNarrow(mq.matches)
    read()
    mq.addEventListener('change', read)
    return () => mq.removeEventListener('change', read)
  }, [query])
  return narrow
}
