import type { AgentRun } from '#/lib/agent'
import { cn } from '#/lib/utils'
import { m } from '#/paraglide/messages'

/* What each turn of an agent cost, while it is still going.

   A total at the end is a number nobody could have acted on. The question
   being answered here is the one somebody asks with their hand near the stop
   button: is this loop converging, or is it going round?

   The bars are the context each turn sent, because that is the shape that
   tells you. A context climbing turn after turn is a loop accumulating rather
   than progressing; one that falls is the compaction working, and that fall
   has to be marked or it reads as work having been lost.

   Deliberately not a charting library. This is a list of numbers scaled into
   a row of divs — four hundred kilobytes to draw twenty bars would be four
   hundred kilobytes on every run page. */

export function AgentSpend({ agent }: { agent: AgentRun }) {
  const turns = agent.turns.filter((t) => t.inputTokens !== null)
  // One bar is not a trend, and a trend is the only thing this is for.
  if (turns.length < 2) return null

  const peak = Math.max(...turns.map((t) => (t.inputTokens ?? 0) + (t.outputTokens ?? 0)), 1)
  const tokens = turns.reduce((sum, t) => sum + (t.inputTokens ?? 0) + (t.outputTokens ?? 0), 0)
  const cost = turns.reduce((sum, t) => sum + (t.cost ?? 0), 0)
  const slowest = Math.max(...turns.map((t) => t.latencyMs ?? 0))

  return (
    <section className="border-b border-rule pb-4 mb-2">
      <div className="flex items-baseline gap-4 flex-wrap">
        <p className="app-label text-bone-faint">{m.agent_spend()}</p>
        <span className="app-data text-bone">{tokens.toLocaleString()} tok</span>
        {/* Only when the definition supplied a rate. This build has no price
            catalogue: a price without an effective date is a number that
            quietly becomes wrong, and a wrong one here would be quoted. */}
        {cost > 0 && <span className="app-data text-copper">${cost.toFixed(4)}</span>}
        {slowest > 0 && (
          <span className="app-micro text-bone-faint ml-auto">
            {m.agent_slowest_turn({ ms: Math.round(slowest) })}
          </span>
        )}
      </div>

      <div className="flex items-end gap-px h-16 mt-3" role="img" aria-label={m.agent_spend()}>
        {turns.map((turn) => {
          const input = turn.inputTokens ?? 0
          const output = turn.outputTokens ?? 0
          const whole = ((input + output) / peak) * 100
          /* Input and output stacked rather than side by side. They are one
             turn's cost, and a reader comparing turns should compare one
             height — but the split is worth seeing, because a loop whose
             input grows while its output does not is a loop re-reading
             itself. */
          return (
            <div
              key={turn.iteration}
              className="flex-1 min-w-0 flex flex-col justify-end h-full group relative"
              title={`${m.agent_turn_n({ n: turn.iteration })} — ${input + output} tok${
                turn.latencyMs ? `, ${Math.round(turn.latencyMs)}ms` : ''
              }`}
            >
              {turn.compacted && (
                /* The mark that stops a drop reading as lost work. It sits
                   above the bar it belongs to: compaction happens before the
                   call, so this turn is the first one that was smaller. */
                <span
                  className="absolute -top-0.5 inset-x-0 h-0.5 bg-verdigris"
                  title={
                    turn.compacted.summarised
                      ? m.agent_compacted_summary({ n: turn.compacted.dropped })
                      : m.agent_compacted_window({ n: turn.compacted.dropped })
                  }
                />
              )}
              <div
                className="bg-copper/70 group-hover:bg-copper transition-colors"
                style={{ height: `${Math.max((output / peak) * 100, whole > 0 ? 1 : 0)}%` }}
              />
              <div
                className="bg-copper/25 group-hover:bg-copper/40 transition-colors"
                style={{ height: `${(input / peak) * 100}%` }}
              />
              {turn.reflected && (
                <span className="absolute -bottom-1 inset-x-0 h-0.5 bg-bone-faint" />
              )}
            </div>
          )
        })}
      </div>

      <div className="flex items-baseline gap-4 flex-wrap app-micro text-bone-faint mt-2">
        <Key className="bg-copper/25" label={m.agent_key_context()} />
        <Key className="bg-copper/70" label={m.agent_key_output()} />
        {turns.some((t) => t.compacted) && (
          <Key className="bg-verdigris" label={m.agent_key_compacted()} />
        )}
        {turns.some((t) => t.reflected) && (
          <Key className="bg-bone-faint" label={m.agent_key_reflected()} />
        )}
      </div>

      {/* Why it stopped, when it stopped for a reason the definition named
          rather than because the model went quiet. */}
      {agent.satisfied && (
        <p className="app-micro text-verdigris mt-3">
          {m.agent_satisfied({ by: agent.satisfied.by })}
        </p>
      )}
    </section>
  )
}

function Key({ className, label }: { className: string; label: string }) {
  return (
    <span className="flex items-center gap-1.5">
      <span className={cn('size-2 shrink-0', className)} aria-hidden="true" />
      {label}
    </span>
  )
}
