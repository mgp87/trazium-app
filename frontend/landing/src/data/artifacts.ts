/* Pre-marked-up artifact listings. Kept as HTML strings rather than run
   through a highlighter: five short listings do not justify a dependency,
   and the palette here is the design system's, not a theme's.
   TODO: hand-marked; swap for shiki if listings ever outgrow this file.

   All content is synthetic demonstration material for the run in ./run.ts. */

export const FORMULA = `<span class="c-key">event_hash</span> = <span class="c-str">blake3</span>( <span class="c-str">canon</span>(event) <span class="c-dim">||</span> prev_hash )`;

export const CHAIN_DIFF = `<span class="c-dim">seq</span>          <span class="c-key">0144</span>  approval.granted
<span class="c-dim">prev_hash</span>    a19c…0517
<span class="c-dim">stored</span>       <span class="c-key">7e21…b8cf</span>
<span class="c-dim">recomputed</span>   <span class="c-bad">c503…2a77</span>
             <span class="c-bad">^ chain broken here</span>`;

export const WORKFLOW_YAML = `<span class="c-dim"># recruiting-screen.yaml</span>
<span class="c-key">version</span>: 1
<span class="c-key">name</span>: recruiting-screen
<span class="c-key">nodes</span>:
  - <span class="c-key">id</span>: fetch_application
    <span class="c-key">type</span>: http.request
  - <span class="c-key">id</span>: screen
    <span class="c-key">type</span>: agent
    <span class="c-key">max_iterations</span>: 6
  - <span class="c-key">id</span>: approve
    <span class="c-key">type</span>: approval
  - <span class="c-key">id</span>: notify_recruiter
    <span class="c-key">type</span>: action.slack`;

export const PROMOTE_CLI = `<span class="c-prompt">$</span> trazium push recruiting-screen.yaml
  definition <span class="c-key">b41f…9d2a</span>  <span class="c-ok">created</span>

<span class="c-prompt">$</span> trazium promote recruiting-screen <span class="c-dim">--env prod</span>
  ref <span class="c-key">prod</span>  8c04…71fe <span class="c-dim">→</span> <span class="c-key">b41f…9d2a</span>
  event <span class="c-str">ref.updated</span>  actor <span class="c-key">user:m.giron</span>`;

export const APPROVAL_EVENT = `{
  <span class="c-key">"seq"</span>: 144,
  <span class="c-key">"event_type"</span>: <span class="c-str">"approval.granted"</span>,
  <span class="c-key">"run_id"</span>: <span class="c-str">"01J8F4QW7XKD3NPZ"</span>,
  <span class="c-key">"step"</span>: <span class="c-str">"approve"</span>,
  <span class="c-key">"actor"</span>: <span class="c-str">"user:d.okoye"</span>,
  <span class="c-key">"reason"</span>: <span class="c-str">"Transcript reviewed; outcome</span>
             <span class="c-str">consistent with the role brief."</span>,
  <span class="c-key">"payload_hash"</span>: <span class="c-str">"5ad9…c410"</span>,
  <span class="c-key">"prev_hash"</span>: <span class="c-str">"a19c…0517"</span>,
  <span class="c-key">"created_at"</span>: <span class="c-str">"2026-07-24T09:16:41Z"</span>
}`;

export const SECRET_STORED = `<span class="c-key">token</span>:   <span class="c-str">"{{secrets.slack_bot_token}}"</span>
<span class="c-key">channel</span>: <span class="c-str">"#hiring-ops"</span>`;

export const SECRET_EXECUTED = `<span class="c-key">token</span>:   <span class="c-dim">●●●●●●●●●●●●●●●●</span>
         <span class="c-dim">resolved in memory, never written</span>
<span class="c-key">channel</span>: <span class="c-str">"#hiring-ops"</span>`;

export const EXPORT_TREE = `export/01J8F4QW7XKD3NPZ/
├── <span class="c-key">events.jsonl</span>        <span class="c-dim">7 events</span>
├── payloads/
│   ├── <span class="c-dim">5ad9…c410</span>
│   └── <span class="c-dim">4b70…ee23</span>
└── <span class="c-key">manifest.json</span>

{
  <span class="c-key">"chain_head"</span>: <span class="c-str">"f6d4…8801"</span>,
  <span class="c-key">"algos"</span>: [<span class="c-str">"blake3"</span>, <span class="c-str">"sha256"</span>],
  <span class="c-key">"sha256"</span>: <span class="c-str">"e7b1…9f30"</span>
}`;

export const VERIFY_REPORT = `<span class="c-prompt">$</span> trazium verify 01J8F4QW7XKD3NPZ

  <span class="c-ok">✓</span> definition.resolve
  <span class="c-ok">✓</span> oversight.attest
  <span class="c-ok">✓</span> secrets.redact
  <span class="c-ok">✓</span> export.manifest
  <span class="c-bad">✖</span> <span class="c-bad">chain.walk — divergence at seq 0144 (approval.granted)</span>

  <span class="c-dim">5 checks · 4 passed · 1 failed</span>
<span class="c-prompt">$</span> echo $?
<span class="c-bad">1</span>`;

export const WORKING_LOOP = `<span class="c-prompt">$</span> trazium login
<span class="c-prompt">$</span> trazium push                      <span class="c-dim"># glob of YAMLs → definitions</span>
<span class="c-prompt">$</span> trazium promote my-workflow <span class="c-dim">--env prod</span>
<span class="c-prompt">$</span> trazium runs <span class="c-dim">--watch</span>
<span class="c-prompt">$</span> trazium verify <span class="c-dim">&lt;run_id&gt;</span>           <span class="c-dim"># CI-friendly exit codes</span>`;
