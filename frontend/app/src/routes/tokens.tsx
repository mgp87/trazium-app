import { useState } from "react";
import { createFileRoute, useRouter } from "@tanstack/react-router";
import { Check, Copy, Plus } from "lucide-react";
import { createToken, listTokens, revokeToken } from "#/lib/api/client";
import {
  Btn,
  Empty,
  Field,
  Input,
  Modal,
  PageHeader,
  Select,
  Stamp,
  Table,
  Td,
  Th,
} from "#/components/ui";
import { relative } from "#/lib/format";
import { cn } from "#/lib/utils";
import { m } from "#/paraglide/messages";
import { getLocale } from "#/paraglide/runtime";
import type { TokenScope } from "#/lib/api/types";

const SCOPES: TokenScope[] = ["read", "write", "deploy", "admin"];

export const Route = createFileRoute("/tokens")({
  loader: async () => ({ tokens: await listTokens() }),
  component: Tokens,
});

function Tokens() {
  const { tokens } = Route.useLoaderData();
  const router = useRouter();
  const locale = getLocale();
  const [newOpen, setNewOpen] = useState(false);
  const [issued, setIssued] = useState<string | null>(null);

  return (
    <>
      <PageHeader
        title={m.tokens_title()}
        subtitle={m.tokens_subtitle()}
        actions={
          <Btn variant="primary" size="sm" onClick={() => setNewOpen(true)}>
            <Plus className="size-3.5" />
            {m.tokens_new()}
          </Btn>
        }
      />

      <p className="app-data text-bone-faint border-l border-copper-deep pl-4 mb-8 max-w-[76ch]">
        {m.tokens_hint()}
      </p>

      <NewTokenDialog
        open={newOpen}
        onClose={() => setNewOpen(false)}
        onIssued={(secret) => {
          setIssued(secret);
          router.invalidate();
        }}
      />

      <IssuedDialog secret={issued} onClose={() => setIssued(null)} />

      {tokens.length === 0 ? (
        <Empty title={m.tokens_empty()} hint={m.tokens_empty_hint()} />
      ) : (
        <Table>
          <thead>
            <tr>
              <Th>{m.tokens_title()}</Th>
              <Th>{m.tokens_scopes()}</Th>
              <Th className="text-right">{m.tokens_lastused()}</Th>
              <Th className="text-right">{m.tokens_expires()}</Th>
              <Th />
            </tr>
          </thead>
          <tbody>
            {tokens.map((token) => (
              <tr
                key={token.id}
                className="transition-colors hover:bg-copper/5"
              >
                <Td className="whitespace-normal">
                  <span className="text-bone">{token.name}</span>
                  <span className="block text-bone-faint mt-0.5">
                    {token.prefix}…
                  </span>
                </Td>
                <Td>
                  <span className="flex flex-wrap gap-1.5">
                    {token.scopes.map((scope) => (
                      <Stamp
                        key={scope}
                        tone={scope === "admin" ? "bad" : "neutral"}
                      >
                        {scope}
                      </Stamp>
                    ))}
                  </span>
                </Td>
                <Td className="text-right text-bone-faint">
                  {token.lastUsedAt
                    ? relative(token.lastUsedAt, locale)
                    : m.common_never()}
                </Td>
                <Td className="text-right text-bone-faint">
                  {token.expiresAt
                    ? relative(token.expiresAt, locale)
                    : m.common_never()}
                </Td>
                <Td className="text-right">
                  <Btn
                    variant="quiet"
                    size="sm"
                    onClick={async () => {
                      await revokeToken(token.id);
                      router.invalidate();
                    }}
                  >
                    {m.tokens_revoke()}
                  </Btn>
                </Td>
              </tr>
            ))}
          </tbody>
        </Table>
      )}
    </>
  );
}

/* A key is issued once. The dialog that creates it hands over to the dialog
   that shows it, and the list only ever sees the prefix afterwards. */
function NewTokenDialog({
  open,
  onClose,
  onIssued,
}: {
  open: boolean;
  onClose: () => void;
  onIssued: (secret: string) => void;
}) {
  const [name, setName] = useState("");
  const [kind, setKind] = useState<"api" | "mcp">("api");
  const [scopes, setScopes] = useState<TokenScope[]>(["read"]);
  const [expiresInDays, setExpiresInDays] = useState<number | null>(90);

  return (
    <Modal
      open={open}
      onClose={onClose}
      title={m.tokens_new()}
      description={m.tokens_new_hint()}
      footer={
        <>
          <Btn size="sm" variant="quiet" onClick={onClose}>
            {m.common_cancel()}
          </Btn>
          <Btn
            size="sm"
            variant="primary"
            disabled={!name.trim() || scopes.length === 0}
            onClick={async () => {
              const { secret } = await createToken({
                name,
                scopes,
                kind,
                expiresInDays,
              });
              onClose();
              setName("");
              onIssued(secret);
            }}
          >
            {m.common_create()}
          </Btn>
        </>
      }
    >
      <Field label={m.common_name()}>
        <Input value={name} onChange={(e) => setName(e.target.value)} />
      </Field>

      <fieldset>
        <legend className="app-label text-bone-faint mb-3">{m.tokens_kind()}</legend>
        <div className="grid sm:grid-cols-2 gap-px bg-rule border border-rule">
          {(
            [
              ["api", m.tokens_kind_api(), m.tokens_kind_api_hint()],
              ["mcp", m.tokens_kind_mcp(), m.tokens_kind_mcp_hint()],
            ] as const
          ).map(([value, label, hint]) => (
            <label
              key={value}
              className={cn(
                "flex gap-3 p-4 bg-ink-raised transition-colors",
                kind === value ? "bg-copper/8" : "hover:bg-rule/40",
              )}
            >
              <input
                type="radio"
                name="token-kind"
                checked={kind === value}
                onChange={() => setKind(value)}
                className="accent-copper mt-1 shrink-0"
              />
              <span className="min-w-0">
                <span className={cn("block", kind === value ? "text-copper" : "text-bone")}>
                  {label}
                </span>
                <span className="app-micro text-bone-faint block mt-1 leading-snug">{hint}</span>
              </span>
            </label>
          ))}
        </div>
      </fieldset>

      <fieldset>
        <legend className="app-label text-bone-faint mb-3">{m.tokens_scopes()}</legend>
        <div className="flex flex-wrap gap-x-6 gap-y-3">
          {SCOPES.map((scope) => (
            <label key={scope} className="flex items-center gap-2">
              <input
                type="checkbox"
                checked={scopes.includes(scope)}
                onChange={(e) =>
                  setScopes((prev) =>
                    e.target.checked ? [...prev, scope] : prev.filter((s) => s !== scope),
                  )
                }
                className="size-4 accent-copper"
              />
              <span className={scope === "admin" ? "text-vermillion" : "text-bone-dim"}>
                {scope}
              </span>
            </label>
          ))}
        </div>
      </fieldset>

      <Field label={m.tokens_expires_in()}>
        <Select
          value={String(expiresInDays ?? "")}
          onChange={(e) => setExpiresInDays(e.target.value ? Number(e.target.value) : null)}
          className="w-full normal-case tracking-normal"
        >
          {[30, 90, 365].map((days) => (
            <option key={days} value={days}>
              {m.tokens_expires_days({ count: String(days) })}
            </option>
          ))}
          <option value="">{m.tokens_expires_never()}</option>
        </Select>
      </Field>
    </Modal>
  );
}

function IssuedDialog({ secret, onClose }: { secret: string | null; onClose: () => void }) {
  const [copied, setCopied] = useState(false);

  return (
    <Modal
      open={Boolean(secret)}
      onClose={onClose}
      title={m.tokens_new()}
      description={m.tokens_secret_once()}
      footer={
        <Btn size="sm" variant="primary" onClick={onClose}>
          {m.common_done()}
        </Btn>
      }
    >
      <div className="flex items-center gap-3 border border-copper-deep bg-ink px-4 py-3">
        <code className="app-data text-copper break-all min-w-0 flex-1">{secret}</code>
        <button
          type="button"
          aria-label={m.common_copy()}
          onClick={() => {
            void navigator.clipboard?.writeText(secret ?? "");
            setCopied(true);
          }}
          className="text-bone-faint hover:text-copper transition-colors shrink-0"
        >
          {copied ? <Check className="size-4 text-copper" /> : <Copy className="size-4" />}
        </button>
      </div>
    </Modal>
  );
}
