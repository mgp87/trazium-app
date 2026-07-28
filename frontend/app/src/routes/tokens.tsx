import { createFileRoute } from "@tanstack/react-router";
import { Plus } from "lucide-react";
import { listTokens } from "#/lib/api/client";
import { Btn, Empty, PageHeader, Stamp, Table, Td, Th } from "#/components/ui";
import { relative } from "#/lib/format";
import { m } from "#/paraglide/messages";
import { getLocale } from "#/paraglide/runtime";

export const Route = createFileRoute("/tokens")({
  loader: async () => ({ tokens: await listTokens() }),
  component: Tokens,
});

function Tokens() {
  const { tokens } = Route.useLoaderData();
  const locale = getLocale();

  return (
    <>
      <PageHeader
        title={m.tokens_title()}
        subtitle={m.tokens_subtitle()}
        actions={
          <Btn variant="primary" size="sm">
            <Plus className="size-3.5" />
            {m.tokens_new()}
          </Btn>
        }
      />

      <p className="app-data text-bone-faint border-l border-copper-deep pl-4 mb-8 max-w-[76ch]">
        {m.tokens_hint()}
      </p>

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
                  <Btn variant="quiet" size="sm">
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
