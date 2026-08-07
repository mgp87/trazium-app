#!/usr/bin/env bash
# Trazium backlog v6 -> GitHub Issues + Project kanban
# Uso: ./trazium_github_setup.sh   (repo por defecto: mgp87/trazium-app)
# Requisitos: gh auth login  &&  gh auth refresh -s project
set -euo pipefail
REPO="${1:-mgp87/trazium-app}"
cd "$(dirname "$0")"

echo "== Labels =="
gh label create "sprint-1" --repo "$REPO" --color 1D76DB --description "Lanzamiento: antes de la boda" --force
gh label create "sprint-2" --repo "$REPO" --color 5319E7 --description "Lanzamiento: alpha a lanzable" --force
gh label create "fast-follow" --repo "$REPO" --color FBCA04 --description "Nov-dic post-launch" --force
gh label create "phase-2" --repo "$REPO" --color BFD4F2 --description "Por tirón de clientes" --force
gh label create "phase-3" --repo "$REPO" --color C2E0C6 --description "GA/Enterprise por deal" --force
gh label create "core" --repo "$REPO" --color B60205 --description "Irretrofiteable" --force
gh label create "shell" --repo "$REPO" --color D93F0B --description "Reemplazable, pragmático" --force
gh label create "concierge" --repo "$REPO" --color 0E8A16 --description "A mano primero" --force
gh label create "M0" --repo "$REPO" --color EDEDED --description "Milestone M0" --force
gh label create "M1" --repo "$REPO" --color EDEDED --description "Milestone M1" --force
gh label create "M10" --repo "$REPO" --color EDEDED --description "Milestone M10" --force
gh label create "M11" --repo "$REPO" --color EDEDED --description "Milestone M11" --force
gh label create "M12" --repo "$REPO" --color EDEDED --description "Milestone M12" --force
gh label create "M12b" --repo "$REPO" --color EDEDED --description "Milestone M12b" --force
gh label create "M13" --repo "$REPO" --color EDEDED --description "Milestone M13" --force
gh label create "M14" --repo "$REPO" --color EDEDED --description "Milestone M14" --force
gh label create "M15" --repo "$REPO" --color EDEDED --description "Milestone M15" --force
gh label create "M16" --repo "$REPO" --color EDEDED --description "Milestone M16" --force
gh label create "M17" --repo "$REPO" --color EDEDED --description "Milestone M17" --force
gh label create "M2" --repo "$REPO" --color EDEDED --description "Milestone M2" --force
gh label create "M3" --repo "$REPO" --color EDEDED --description "Milestone M3" --force
gh label create "M4" --repo "$REPO" --color EDEDED --description "Milestone M4" --force
gh label create "M5" --repo "$REPO" --color EDEDED --description "Milestone M5" --force
gh label create "M6" --repo "$REPO" --color EDEDED --description "Milestone M6" --force
gh label create "M7" --repo "$REPO" --color EDEDED --description "Milestone M7" --force
gh label create "M8" --repo "$REPO" --color EDEDED --description "Milestone M8" --force
gh label create "M9" --repo "$REPO" --color EDEDED --description "Milestone M9" --force

echo "== Issues (87) =="
gh issue create --repo "$REPO" --title "F-001 · Monorepo + CI interno (2d)" --label "sprint-1,M0,shell" --body-file "issue_bodies/F-001.md" > /dev/null && echo "  F-001 ok"
gh issue create --repo "$REPO" --title "F-002 · Esquema multitenant + RLS (2d)" --label "sprint-1,M0,core" --body-file "issue_bodies/F-002.md" > /dev/null && echo "  F-002 ok"
gh issue create --repo "$REPO" --title "F-003 · Payload store (R2/S3/fs) (1d)" --label "sprint-1,M0,core" --body-file "issue_bodies/F-003.md" > /dev/null && echo "  F-003 ok"
gh issue create --repo "$REPO" --title "F-004 · API pública /v1 + tokens (1.5d)" --label "sprint-1,M0,core" --body-file "issue_bodies/F-004.md" > /dev/null && echo "  F-004 ok"
gh issue create --repo "$REPO" --title "F-010 · JSON canónico + hashing (2d)" --label "sprint-1,M1,core" --body-file "issue_bodies/F-010.md" > /dev/null && echo "  F-010 ok"
gh issue create --repo "$REPO" --title "F-011 · Event log append-only + vista raw (3d)" --label "sprint-1,M1,core" --body-file "issue_bodies/F-011.md" > /dev/null && echo "  F-011 ok"
gh issue create --repo "$REPO" --title "F-012 · Verificación de cadena (1.5d)" --label "sprint-1,M1,core" --body-file "issue_bodies/F-012.md" > /dev/null && echo "  F-012 ok"
gh issue create --repo "$REPO" --title "F-013 · Definiciones content-addressed + upload (2d)" --label "sprint-1,M1,core" --body-file "issue_bodies/F-013.md" > /dev/null && echo "  F-013 ok"
gh issue create --repo "$REPO" --title "F-014 · Refs, entornos y promote (1.5d)" --label "sprint-1,M1,core" --body-file "issue_bodies/F-014.md" > /dev/null && echo "  F-014 ok"
gh issue create --repo "$REPO" --title "F-015 · CLI mínima trazium (2d)" --label "sprint-1,M1,core" --body-file "issue_bodies/F-015.md" > /dev/null && echo "  F-015 ok"
gh issue create --repo "$REPO" --title "F-016 · Quickstart CI/CD del cliente (1d)" --label "sprint-1,M1,shell" --body-file "issue_bodies/F-016.md" > /dev/null && echo "  F-016 ok"
gh issue create --repo "$REPO" --title "F-020 · Motor de runs + lista de runs (5d)" --label "sprint-1,M2,core" --body-file "issue_bodies/F-020.md" > /dev/null && echo "  F-020 ok"
gh issue create --repo "$REPO" --title "F-021 · Scheduler, cola y concurrencia por tenant (3d)" --label "sprint-1,M2,core" --body-file "issue_bodies/F-021.md" > /dev/null && echo "  F-021 ok"
gh issue create --repo "$REPO" --title "F-022 · Nodos: triggers (2d)" --label "sprint-1,M2,shell" --body-file "issue_bodies/F-022.md" > /dev/null && echo "  F-022 ok"
gh issue create --repo "$REPO" --title "F-023 · Nodos: lógica + sandbox JS (3d) (el sandbox)" --label "fast-follow,M2,core" --body-file "issue_bodies/F-023.md" > /dev/null && echo "  F-023 ok"
gh issue create --repo "$REPO" --title "F-024 · Nodos: acciones (2d)" --label "sprint-2,M2,shell" --body-file "issue_bodies/F-024.md" > /dev/null && echo "  F-024 ok"
gh issue create --repo "$REPO" --title "F-025 · Límites por-run (1d)" --label "sprint-1,M2,core" --body-file "issue_bodies/F-025.md" > /dev/null && echo "  F-025 ok"
gh issue create --repo "$REPO" --title "F-030 · Credenciales BYOK (2.5d)" --label "sprint-2,M3,core" --body-file "issue_bodies/F-030.md" > /dev/null && echo "  F-030 ok"
gh issue create --repo "$REPO" --title "F-031 · Nodo LLM call (2d)" --label "sprint-2,M3,core" --body-file "issue_bodies/F-031.md" > /dev/null && echo "  F-031 ok"
gh issue create --repo "$REPO" --title "F-032 · Agent loop (3d)" --label "sprint-2,M3,core" --body-file "issue_bodies/F-032.md" > /dev/null && echo "  F-032 ok"
gh issue create --repo "$REPO" --title "F-033 · Human-in-the-loop (2.5d)" --label "fast-follow,M3,core" --body-file "issue_bodies/F-033.md" > /dev/null && echo "  F-033 ok"
gh issue create --repo "$REPO" --title "F-034 · Secrets del workspace (1d)" --label "sprint-2,M3,core" --body-file "issue_bodies/F-034.md" > /dev/null && echo "  F-034 ok"
gh issue create --repo "$REPO" --title "F-040 · Timeline de ejecución (3d) (la demo ES el producto)" --label "sprint-2,M4,core" --body-file "issue_bodies/F-040.md" > /dev/null && echo "  F-040 ok"
gh issue create --repo "$REPO" --title "F-041 · Re-run desde paso (2d)" --label "fast-follow,M4,core" --body-file "issue_bodies/F-041.md" > /dev/null && echo "  F-041 ok"
gh issue create --repo "$REPO" --title "F-042 · Vista de agente (1d) [post-beta ok]" --label "phase-2,M4" --body-file "issue_bodies/F-042.md" > /dev/null && echo "  F-042 ok"
gh issue create --repo "$REPO" --title "F-050 · App + auth + orgs (3d)" --label "sprint-2,M5,shell" --body-file "issue_bodies/F-050.md" > /dev/null && echo "  F-050 ok"
gh issue create --repo "$REPO" --title "F-051 · Billing Stripe (2d)" --label "fast-follow,M5,shell" --body-file "issue_bodies/F-051.md" > /dev/null && echo "  F-051 ok"
gh issue create --repo "$REPO" --title "F-052 · Enforcement de cuotas (2d)" --label "fast-follow,M5,core" --body-file "issue_bodies/F-052.md" > /dev/null && echo "  F-052 ok"
gh issue create --repo "$REPO" --title "F-053 · Editor visual de workflows (5d)" --label "fast-follow,M5,shell" --body-file "issue_bodies/F-053.md" > /dev/null && echo "  F-053 ok"
gh issue create --repo "$REPO" --title "F-054 · Onboarding wizard (1d) [post-beta ok" --label "fast-follow,M5,concierge" --body-file "issue_bodies/F-054.md" > /dev/null && echo "  F-054 ok"
gh issue create --repo "$REPO" --title "F-060 · Workflow screening de CVs (2d)" --label "phase-2,M6,concierge" --body-file "issue_bodies/F-060.md" > /dev/null && echo "  F-060 ok"
gh issue create --repo "$REPO" --title "F-061 · Workflow síntesis de entrevistas (1d)" --label "phase-2,M6,concierge" --body-file "issue_bodies/F-061.md" > /dev/null && echo "  F-061 ok"
gh issue create --repo "$REPO" --title "F-062 · Plantilla de evidencia AI Act (1d)" --label "phase-2,M6,concierge" --body-file "issue_bodies/F-062.md" > /dev/null && echo "  F-062 ok"
gh issue create --repo "$REPO" --title "F-063 · Instalación del package (1d)" --label "phase-2,M6,concierge" --body-file "issue_bodies/F-063.md" > /dev/null && echo "  F-063 ok"
gh issue create --repo "$REPO" --title "F-070 · Observabilidad interna (1d)" --label "phase-2,M7,shell" --body-file "issue_bodies/F-070.md" > /dev/null && echo "  F-070 ok"
gh issue create --repo "$REPO" --title "F-071 · Backups + runbook (1d)" --label "phase-2,M7,core" --body-file "issue_bodies/F-071.md" > /dev/null && echo "  F-071 ok"
gh issue create --repo "$REPO" --title "F-072 · Seguridad de lanzamiento (1d)" --label "sprint-2,M7,core" --body-file "issue_bodies/F-072.md" > /dev/null && echo "  F-072 ok"
gh issue create --repo "$REPO" --title "F-073 · Docs mínimas (2d)" --label "sprint-2,M7,shell" --body-file "issue_bodies/F-073.md" > /dev/null && echo "  F-073 ok"
gh issue create --repo "$REPO" --title "F-080 · CLI completa (1.5d)" --label "phase-2,M8" --body-file "issue_bodies/F-080.md" > /dev/null && echo "  F-080 ok"
gh issue create --repo "$REPO" --title "F-081 · OpenAPI + docs API (1d)" --label "phase-2,M8" --body-file "issue_bodies/F-081.md" > /dev/null && echo "  F-081 ok"
gh issue create --repo "$REPO" --title "F-082 · GitHub Action oficial (0.5d)" --label "phase-2,M8" --body-file "issue_bodies/F-082.md" > /dev/null && echo "  F-082 ok"
gh issue create --repo "$REPO" --title "F-083 · Diff de versiones en UI (1d)" --label "phase-2,M8" --body-file "issue_bodies/F-083.md" > /dev/null && echo "  F-083 ok"
gh issue create --repo "$REPO" --title "F-150 · Agent harness engineering (3d)" --label "phase-3,M9,core" --body-file "issue_bodies/F-150.md" > /dev/null && echo "  F-150 ok"
gh issue create --repo "$REPO" --title "F-151 · Loop engineering (3d)" --label "phase-3,M9,core" --body-file "issue_bodies/F-151.md" > /dev/null && echo "  F-151 ok"
gh issue create --repo "$REPO" --title "F-152 · Human-on-the-loop: supervisión en vivo (3d)" --label "phase-3,M9,core" --body-file "issue_bodies/F-152.md" > /dev/null && echo "  F-152 ok"
gh issue create --repo "$REPO" --title "F-153 · Human-in-command: mando y kill-switch (3d)" --label "phase-3,M9,core" --body-file "issue_bodies/F-153.md" > /dev/null && echo "  F-153 ok"
gh issue create --repo "$REPO" --title "F-090 · Export JSONL + manifest (2d)" --label "phase-2,M10,core" --body-file "issue_bodies/F-090.md" > /dev/null && echo "  F-090 ok"
gh issue create --repo "$REPO" --title "F-091 · Verificador standalone OSS (2d)" --label "phase-2,M10" --body-file "issue_bodies/F-091.md" > /dev/null && echo "  F-091 ok"
gh issue create --repo "$REPO" --title "F-092 · Sello en el export + página de verificación (1d)" --label "phase-2,M10" --body-file "issue_bodies/F-092.md" > /dev/null && echo "  F-092 ok"
gh issue create --repo "$REPO" --title "F-100 · Cassettes (3d)" --label "phase-2,M11,core" --body-file "issue_bodies/F-100.md" > /dev/null && echo "  F-100 ok"
gh issue create --repo "$REPO" --title "F-101 · Fault injection (2d)" --label "phase-2,M11" --body-file "issue_bodies/F-101.md" > /dev/null && echo "  F-101 ok"
gh issue create --repo "$REPO" --title "F-102 · Suites en CI (2d)" --label "phase-2,M11" --body-file "issue_bodies/F-102.md" > /dev/null && echo "  F-102 ok"
gh issue create --repo "$REPO" --title "F-110 · Policies versionadas ejecutables (3d)" --label "phase-2,M12,core" --body-file "issue_bodies/F-110.md" > /dev/null && echo "  F-110 ok"
gh issue create --repo "$REPO" --title "F-111 · Policies org-wide + herencia (2d)" --label "phase-2,M12" --body-file "issue_bodies/F-111.md" > /dev/null && echo "  F-111 ok"
gh issue create --repo "$REPO" --title "F-112 · Alertas (2d)" --label "phase-2,M12" --body-file "issue_bodies/F-112.md" > /dev/null && echo "  F-112 ok"
gh issue create --repo "$REPO" --title "F-115 · IR compartida + importador n8n (CLI)" --label "phase-2,M12b,core" --body-file "issue_bodies/F-115.md" > /dev/null && echo "  F-115 ok"
gh issue create --repo "$REPO" --title "F-116 · Adaptador Flowise" --label "phase-2,M12b,shell" --body-file "issue_bodies/F-116.md" > /dev/null && echo "  F-116 ok"
gh issue create --repo "$REPO" --title "F-117 · Adaptador Make" --label "phase-2,M12b,shell" --body-file "issue_bodies/F-117.md" > /dev/null && echo "  F-117 ok"
gh issue create --repo "$REPO" --title "F-120 · Tiers Pro/Business (2d)" --label "phase-3,M13" --body-file "issue_bodies/F-120.md" > /dev/null && echo "  F-120 ok"
gh issue create --repo "$REPO" --title "F-121 · Packages self-serve (2d)" --label "phase-3,M13" --body-file "issue_bodies/F-121.md" > /dev/null && echo "  F-121 ok"
gh issue create --repo "$REPO" --title "F-122 · Packages Sales/Support (1d esqueleto c/u)" --label "phase-3,M13" --body-file "issue_bodies/F-122.md" > /dev/null && echo "  F-122 ok"
gh issue create --repo "$REPO" --title "F-130 · RBAC (3d)" --label "phase-3,M14" --body-file "issue_bodies/F-130.md" > /dev/null && echo "  F-130 ok"
gh issue create --repo "$REPO" --title "F-131 · SSO OIDC (3d)" --label "phase-3,M14" --body-file "issue_bodies/F-131.md" > /dev/null && echo "  F-131 ok"
gh issue create --repo "$REPO" --title "F-132 · Multi-entorno completo (2d)" --label "phase-3,M14" --body-file "issue_bodies/F-132.md" > /dev/null && echo "  F-132 ok"
gh issue create --repo "$REPO" --title "F-133 · Audit del plano de control (2d)" --label "phase-3,M14" --body-file "issue_bodies/F-133.md" > /dev/null && echo "  F-133 ok"
gh issue create --repo "$REPO" --title "F-140 · Artefacto self-hosted (5d)" --label "phase-3,M15,core" --body-file "issue_bodies/F-140.md" > /dev/null && echo "  F-140 ok"
gh issue create --repo "$REPO" --title "F-141 · Provisioning Dedicated (3d)" --label "phase-3,M15" --body-file "issue_bodies/F-141.md" > /dev/null && echo "  F-141 ok"
gh issue create --repo "$REPO" --title "F-142 · Updates offline + docs enterprise (3d)" --label "phase-3,M15" --body-file "issue_bodies/F-142.md" > /dev/null && echo "  F-142 ok"
gh issue create --repo "$REPO" --title "F-143 · Compliance Pack AI Act (4d)" --label "phase-3,M15" --body-file "issue_bodies/F-143.md" > /dev/null && echo "  F-143 ok"
gh issue create --repo "$REPO" --title "F-160 · Explainability report por run (2d)" --label "phase-3,M16,core" --body-file "issue_bodies/F-160.md" > /dev/null && echo "  F-160 ok"
gh issue create --repo "$REPO" --title "F-161 · Risk register por workflow (2d)" --label "phase-3,M16" --body-file "issue_bodies/F-161.md" > /dev/null && echo "  F-161 ok"
gh issue create --repo "$REPO" --title "F-162 · Documentación técnica Anexo IV autogenerada (3d)" --label "phase-3,M16" --body-file "issue_bodies/F-162.md" > /dev/null && echo "  F-162 ok"
gh issue create --repo "$REPO" --title "F-163 · Evals continuas y drift (3d)" --label "phase-3,M16,core" --body-file "issue_bodies/F-163.md" > /dev/null && echo "  F-163 ok"
gh issue create --repo "$REPO" --title "F-164 · FRIA generator (2d)" --label "phase-3,M16" --body-file "issue_bodies/F-164.md" > /dev/null && echo "  F-164 ok"
gh issue create --repo "$REPO" --title "F-165 · Transparency toolkit" --label "phase-3,M16" --body-file "issue_bodies/F-165.md" > /dev/null && echo "  F-165 ok"
gh issue create --repo "$REPO" --title "F-166 · Post-market monitoring + incidentes graves (2d)" --label "phase-3,M16" --body-file "issue_bodies/F-166.md" > /dev/null && echo "  F-166 ok"
gh issue create --repo "$REPO" --title "F-167 · Dashboards operativos (2d)" --label "phase-3,M16,shell" --body-file "issue_bodies/F-167.md" > /dev/null && echo "  F-167 ok"
gh issue create --repo "$REPO" --title "F-168 · Export OpenTelemetry (1d)" --label "phase-3,M16,shell" --body-file "issue_bodies/F-168.md" > /dev/null && echo "  F-168 ok"
gh issue create --repo "$REPO" --title "F-169 · Bias & fairness eval harness (3d)" --label "phase-3,M16,core" --body-file "issue_bodies/F-169.md" > /dev/null && echo "  F-169 ok"
gh issue create --repo "$REPO" --title "F-170 · Accountable owner por definición y entorno (2.5d)" --label "phase-3,M17,core" --body-file "issue_bodies/F-170.md" > /dev/null && echo "  F-170 ok"
gh issue create --repo "$REPO" --title "F-171 · Inventario de IA y Shadow AI (2d)" --label "phase-3,M17" --body-file "issue_bodies/F-171.md" > /dev/null && echo "  F-171 ok"
gh issue create --repo "$REPO" --title "F-172 · Evaluación de impacto como gate de promoción (1.5d)" --label "phase-3,M17,core" --body-file "issue_bodies/F-172.md" > /dev/null && echo "  F-172 ok"
gh issue create --repo "$REPO" --title "F-173 · Capa de control convergente (3d)" --label "phase-3,M17" --body-file "issue_bodies/F-173.md" > /dev/null && echo "  F-173 ok"
gh issue create --repo "$REPO" --title "F-174 · ISO/IEC 42001 evidence pack (2.5d)" --label "phase-3,M17" --body-file "issue_bodies/F-174.md" > /dev/null && echo "  F-174 ok"
gh issue create --repo "$REPO" --title "F-175 · Autoridad de veto documentada (1.5d)" --label "phase-3,M17,core" --body-file "issue_bodies/F-175.md" > /dev/null && echo "  F-175 ok"
gh issue create --repo "$REPO" --title "F-176 · Riesgo de modelo en el registro operativo (2d)" --label "phase-3,M17,shell" --body-file "issue_bodies/F-176.md" > /dev/null && echo "  F-176 ok"
gh issue create --repo "$REPO" --title "F-177 · Alfabetización por rol — Art. 4 (1d)" --label "phase-3,M17,shell" --body-file "issue_bodies/F-177.md" > /dev/null && echo "  F-177 ok"

echo "== Project kanban =="
OWNER="${REPO%%/*}"
PROJECT_URL=$(gh project create --owner "$OWNER" --title "Trazium Roadmap" --format json --jq .url)
PROJECT_NUM="${PROJECT_URL##*/}"
echo "Project: $PROJECT_URL"

echo "== Vinculando issues =="
gh issue list --repo "$REPO" --limit 200 --json url --jq '.[].url' | while read -r u; do
  gh project item-add "$PROJECT_NUM" --owner "$OWNER" --url "$u" > /dev/null
done
echo "87 issues en el board."
echo ""
echo "Pasos manuales finales (2 min en $PROJECT_URL):"
echo "  1. Vista Board -> group by: Labels o filtro label:sprint-1"
echo "  2. Column limit = 1 en In Progress (tu regla WIP=1)"
