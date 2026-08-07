import { cn } from '#/lib/utils'

/* A face, or the next best thing.

   Most accounts have no picture, so the monogram is the designed state rather
   than a grey placeholder waiting for an upload. Its tint is derived from the
   name, which makes two people in the same list distinguishable at a glance
   without anybody choosing a colour. */

const TINTS = [
  'bg-copper/15 text-copper',
  'bg-verdigris/15 text-verdigris',
  'bg-vermillion/15 text-vermillion',
  'bg-rule-strong text-bone',
  'bg-copper-deep/30 text-copper-bright',
]

function initials(name: string): string {
  const parts = name.trim().split(/\s+/).filter(Boolean)
  if (parts.length === 0) return '?'
  const first = parts[0][0] ?? ''
  const last = parts.length > 1 ? (parts[parts.length - 1][0] ?? '') : ''
  return (first + last).toUpperCase()
}

function tintFor(name: string): string {
  let h = 0
  for (let i = 0; i < name.length; i++) h = (h * 31 + name.charCodeAt(i)) >>> 0
  return TINTS[h % TINTS.length]
}

export function Avatar({
  name,
  src,
  size = 'md',
  className,
}: {
  name: string
  src?: string | null
  size?: 'sm' | 'md' | 'lg'
  className?: string
}) {
  const box =
    size === 'sm'
      ? 'size-7 text-[0.6875rem]'
      : size === 'lg'
        ? 'size-20 text-2xl'
        : 'size-9 text-xs'

  if (src) {
    return (
      <img
        src={src}
        alt=""
        aria-hidden="true"
        className={cn('shrink-0 border border-rule object-cover', box, className)}
      />
    )
  }

  return (
    <span
      aria-hidden="true"
      className={cn(
        'shrink-0 inline-flex items-center justify-center border border-rule',
        'app-label tracking-normal font-semibold',
        box,
        tintFor(name),
        className,
      )}
    >
      {initials(name)}
    </span>
  )
}
