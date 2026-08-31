import {
  BadgeCheck,
  Ban,
  BookLock,
  Bot,
  Boxes,
  Braces,
  CalendarClock,
  ClipboardList,
  Clock,
  Cloud,
  Columns3,
  Contact,
  CreditCard,
  Database,
  Eye,
  Filter,
  FolderTree,
  Gavel,
  GitBranch,
  GitCommitHorizontal,
  GitFork,
  GitMerge,
  GitPullRequest,
  Globe,
  Hand,
  Inbox,
  Library,
  ListTodo,
  type LucideIcon,
  Mail,
  Megaphone,
  MessageSquare,
  Network,
  NotebookText,
  Phone,
  Regex,
  Repeat,
  ScanEye,
  Send,
  ShieldAlert,
  ShieldQuestion,
  Sparkles,
  SquareCheckBig,
  SquareKanban,
  Table2,
  Ticket,
  Users,
  Webhook,
} from 'lucide-react'
import type { FieldSpec, NodeFamily, NodeKind } from '#/lib/api/types'
import { m } from '#/paraglide/messages'

export interface KindSpec {
  kind: NodeKind
  family: NodeFamily
  label: () => string
  /** One line shown in the palette and on the node's tooltip. */
  blurb: () => string
  icon: LucideIcon
  /** Search terms beyond the label, so "post", "curl" and "api" all find HTTP. */
  keywords: string[]
  fields: FieldSpec[]
  /** Which config key becomes the node's summary line on the canvas. */
  summaryKey?: string
  /** Branch-like nodes emit labelled outputs. */
  outputs?: string[]
  hasInput?: boolean
}

/* The model node is provider-generic on purpose: BYOK means the customer
   brings whichever provider they already pay for, including one they host
   themselves. `base_url` is what makes a local or self-hosted endpoint work. */
const PROVIDERS = [
  'anthropic',
  'openai',
  'google',
  'azure-openai',
  'groq',
  'mistral',
  'bedrock',
  'vertex',
  'ollama',
  'openai-compatible',
]

export const KINDS: KindSpec[] = [
  /* ------------------------------------------------------------ triggers */
  {
    kind: 'trigger.webhook',
    family: 'trigger',
    label: m.node_trigger_webhook,
    blurb: m.node_trigger_webhook_blurb,
    icon: Webhook,
    keywords: ['http', 'post', 'inbound', 'callback', 'hook'],
    hasInput: false,
    summaryKey: 'path',
    fields: [
      {
        key: 'path',
        type: 'text',
        label: 'path',
        placeholder: '/hooks/applications',
      },
      {
        key: 'hmac',
        type: 'boolean',
        label: 'hmac',
        help: m.field_help_hmac(),
      },
      { key: 'secret', type: 'secret', label: 'secret' },
    ],
  },
  {
    kind: 'trigger.cron',
    family: 'trigger',
    label: m.node_trigger_cron,
    blurb: m.node_trigger_cron_blurb,
    icon: CalendarClock,
    keywords: ['schedule', 'cron', 'timer', 'nightly', 'periodic'],
    hasInput: false,
    summaryKey: 'schedule',
    fields: [
      {
        key: 'schedule',
        type: 'text',
        label: 'schedule',
        placeholder: '0 6 * * *',
        help: m.field_help_cron(),
      },
      { key: 'timezone', type: 'text', label: 'timezone', placeholder: 'UTC' },
      {
        key: 'catch_up',
        type: 'boolean',
        label: 'catch_up',
        help: m.field_help_catch_up(),
      },
      {
        key: 'jitter_s',
        type: 'number',
        label: 'jitter_s',
        help: m.field_help_jitter(),
      },
    ],
  },
  {
    kind: 'trigger.manual',
    family: 'trigger',
    label: m.node_trigger_manual,
    blurb: m.node_trigger_manual_blurb,
    icon: Hand,
    keywords: ['manual', 'button', 'run', 'start'],
    hasInput: false,
    summaryKey: 'label',
    fields: [
      {
        key: 'label',
        type: 'text',
        label: 'label',
        placeholder: 'Run screening',
      },
      {
        key: 'allowed_roles',
        type: 'list',
        label: 'allowed_roles',
        help: m.field_help_allowed_roles(),
      },
      {
        key: 'input_schema',
        type: 'code',
        label: 'input_schema',
        languageKey: 'schema_format',
        help: m.field_help_input_schema(),
      },
      {
        key: 'confirm',
        type: 'boolean',
        label: 'confirm',
        help: m.field_help_confirm(),
      },
    ],
  },

  {
    kind: 'trigger.form',
    family: 'trigger',
    label: m.node_trigger_form,
    blurb: m.node_trigger_form_blurb,
    icon: ClipboardList,
    keywords: [
      'form',
      'typeform',
      'survey',
      'google forms',
      'tally',
      'jotform',
      'submission',
      'response',
    ],
    hasInput: false,
    summaryKey: 'provider',
    fields: [
      {
        key: 'provider',
        type: 'select',
        label: 'provider',
        options: ['typeform', 'google_forms', 'tally', 'jotform'],
      },
      { key: 'credentials', type: 'secret', label: 'credentials' },
      { key: 'form_id', type: 'text', label: 'form_id' },
    ],
  },
  {
    kind: 'trigger.inbox',
    family: 'trigger',
    label: m.node_trigger_inbox,
    blurb: m.node_trigger_inbox_blurb,
    icon: Inbox,
    keywords: ['email', 'gmail', 'outlook', 'imap', 'inbox', 'received', 'mail'],
    hasInput: false,
    summaryKey: 'provider',
    fields: [
      {
        key: 'provider',
        type: 'select',
        label: 'provider',
        options: ['gmail', 'outlook', 'imap'],
      },
      { key: 'credentials', type: 'secret', label: 'credentials' },
      { key: 'folder', type: 'text', label: 'folder', placeholder: 'INBOX' },
      {
        key: 'query',
        type: 'text',
        label: 'query',
        placeholder: 'from:applications@',
      },
    ],
  },

  /* --------------------------------------------------------------- logic */
  {
    kind: 'logic.branch',
    family: 'logic',
    label: m.node_logic_branch,
    blurb: m.node_logic_branch_blurb,
    icon: GitBranch,
    keywords: ['if', 'else', 'condition', 'switch', 'route'],
    summaryKey: 'expression',
    outputs: ['true', 'false'],
    fields: [
      {
        key: 'expression',
        type: 'text',
        label: 'expression',
        placeholder: 'score < 50',
      },
      {
        key: 'on_missing',
        type: 'select',
        label: 'on_missing',
        options: ['false', 'true', 'fail_run'],
        help: m.field_help_on_missing(),
      },
      {
        key: 'note',
        type: 'textarea',
        label: 'note',
        help: m.field_help_note(),
      },
    ],
  },
  {
    kind: 'logic.filter',
    family: 'logic',
    label: m.node_logic_filter,
    blurb: m.node_logic_filter_blurb,
    icon: Filter,
    keywords: ['filter', 'where', 'keep', 'drop', 'reject'],
    summaryKey: 'expression',
    fields: [
      {
        key: 'expression',
        type: 'text',
        label: 'expression',
        placeholder: 'item.status == "open"',
      },
      {
        key: 'mode',
        type: 'select',
        label: 'mode',
        options: ['keep', 'drop'],
        help: m.field_help_filter_mode(),
      },
      {
        key: 'on_empty',
        type: 'select',
        label: 'on_empty',
        options: ['continue', 'fail_run', 'skip_rest'],
        help: m.field_help_on_empty(),
      },
    ],
  },
  {
    kind: 'logic.loop',
    family: 'logic',
    label: m.node_logic_loop,
    blurb: m.node_logic_loop_blurb,
    icon: Repeat,
    keywords: ['loop', 'foreach', 'iterate', 'batch', 'map'],
    summaryKey: 'over',
    fields: [
      { key: 'over', type: 'text', label: 'over', placeholder: '{{items}}' },
      { key: 'max_iterations', type: 'number', label: 'max_iterations' },
      { key: 'concurrency', type: 'number', label: 'concurrency' },
    ],
  },
  {
    kind: 'logic.merge',
    family: 'logic',
    label: m.node_logic_merge,
    blurb: m.node_logic_merge_blurb,
    icon: GitMerge,
    keywords: ['merge', 'join', 'combine', 'collect', 'fan-in'],
    summaryKey: 'mode',
    fields: [
      {
        key: 'mode',
        type: 'select',
        label: 'mode',
        options: ['append', 'zip', 'first_wins'],
      },
      {
        key: 'wait_for_all',
        type: 'boolean',
        label: 'wait_for_all',
        help: m.field_help_wait_for_all(),
      },
      {
        key: 'key',
        type: 'text',
        label: 'key',
        placeholder: 'candidate_id',
        help: m.field_help_merge_key(),
      },
    ],
  },
  {
    kind: 'logic.wait',
    family: 'logic',
    label: m.node_logic_wait,
    blurb: m.node_logic_wait_blurb,
    icon: Clock,
    keywords: ['wait', 'delay', 'sleep', 'pause', 'throttle'],
    summaryKey: 'duration',
    fields: [
      {
        key: 'mode',
        type: 'select',
        label: 'mode',
        options: ['duration', 'until', 'signal'],
        help: m.field_help_wait_mode(),
      },
      {
        key: 'duration',
        type: 'text',
        label: 'duration',
        placeholder: '30s',
        help: m.field_help_wait(),
      },
      {
        key: 'until',
        type: 'text',
        label: 'until',
        placeholder: '2026-08-01T09:00:00Z',
      },
      {
        key: 'signal',
        type: 'text',
        label: 'signal',
        placeholder: 'candidate.replied',
      },
    ],
  },

  /* ---------------------------------------------------------------- code */
  {
    kind: 'code.custom',
    family: 'code',
    label: m.node_code_custom,
    blurb: m.node_code_custom_blurb,
    icon: Braces,
    keywords: ['code', 'script', 'javascript', 'js', 'python', 'py', 'custom', 'transform'],
    summaryKey: 'language',
    fields: [
      {
        key: 'language',
        type: 'select',
        label: 'language',
        options: ['javascript', 'python'],
        help: m.field_help_language(),
      },
      { key: 'source', type: 'code', label: 'source', languageKey: 'language' },
      {
        key: 'timeout_ms',
        type: 'number',
        label: 'timeout_ms',
        help: m.field_help_sandbox(),
      },
      { key: 'memory_mb', type: 'number', label: 'memory_mb' },
    ],
  },

  /* --------------------------------------------------------- connections */
  {
    kind: 'connection.http',
    family: 'connection',
    label: m.node_conn_http,
    blurb: m.node_conn_http_blurb,
    icon: Globe,
    keywords: ['http', 'rest', 'api', 'fetch', 'curl', 'get', 'post', 'request'],
    summaryKey: 'url',
    fields: [
      {
        key: 'method',
        type: 'select',
        label: 'method',
        options: ['GET', 'POST', 'PUT', 'PATCH', 'DELETE'],
      },
      {
        key: 'url',
        type: 'text',
        label: 'url',
        placeholder: 'https://api.example/v1/resource',
      },
      {
        key: 'headers',
        type: 'textarea',
        label: 'headers',
        placeholder: 'Authorization: Bearer {{secrets.api_key}}',
      },
      { key: 'body', type: 'textarea', label: 'body' },
      { key: 'timeout_ms', type: 'number', label: 'timeout_ms' },
      { key: 'retries', type: 'number', label: 'retries' },
    ],
  },
  {
    kind: 'connection.sql',
    family: 'connection',
    label: m.node_conn_sql,
    blurb: m.node_conn_sql_blurb,
    icon: Database,
    keywords: ['sql', 'postgres', 'database', 'query', 'select', 'db'],
    summaryKey: 'query',
    fields: [
      { key: 'connection', type: 'secret', label: 'connection' },
      { key: 'query', type: 'code', label: 'query' },
      { key: 'timeout_ms', type: 'number', label: 'timeout_ms' },
    ],
  },
  {
    kind: 'connection.rag',
    family: 'connection',
    label: m.node_conn_rag,
    blurb: m.node_conn_rag_blurb,
    icon: Library,
    keywords: [
      'rag',
      'vector',
      'embedding',
      'retrieval',
      'knowledge',
      'search',
      'pgvector',
      'qdrant',
      'pinecone',
      'weaviate',
      'chroma',
      'milvus',
      'elastic',
    ],
    summaryKey: 'endpoint',
    /* Bring your own retrieval: Trazium does not host a vector database, and
       one that insisted would be asking every customer to move their corpus
       somewhere with a second set of access rules. What this node adds over a
       raw HTTP call is the shape of the answer — everything downstream reads
       `matches` whatever is behind it. */
    fields: [
      {
        key: 'provider',
        type: 'select',
        label: 'provider',
        /* Presets, not integrations. They fill in the path, the header a key
           goes in and what each product calls `top_k` — the endpoint is still
           yours, because on-prem is the case that matters most and a preset
           that assumed a hostname would be useless for it. `custom` is an
           endpoint and a JSON body, which is what anything not listed needs. */
        options: [
          'custom',
          'qdrant',
          'pinecone',
          'elasticsearch',
          'opensearch',
          'azure_ai_search',
          'milvus',
          'chroma',
          'weaviate',
        ],
      },
      {
        key: 'endpoint',
        type: 'text',
        label: 'endpoint',
        placeholder: 'https://rag.internal/query',
      },
      { key: 'credentials', type: 'secret', label: 'credentials' },
      { key: 'index', type: 'text', label: 'index', placeholder: 'policy-clauses' },
      {
        key: 'query',
        type: 'text',
        label: 'query',
        placeholder: '{{input.question}}',
      },
      // Only for the products that search on a vector rather than on text.
      { key: 'vector', type: 'text', label: 'vector', placeholder: '{{embed.vector}}' },
      { key: 'top_k', type: 'number', label: 'top_k' },
      {
        key: 'filters',
        type: 'textarea',
        label: 'filters',
        placeholder: 'jurisdiction: EU',
      },
      // Yours, for the products whose query language only you can write.
      { key: 'body', type: 'textarea', label: 'body' },
      // Only when your documents are not under the usual field names.
      {
        key: 'matches_at',
        type: 'text',
        label: 'matches_at',
        placeholder: 'data.hits',
      },
      { key: 'text_at', type: 'text', label: 'text_at', placeholder: 'payload.passage' },
      { key: 'timeout_ms', type: 'number', label: 'timeout_ms' },
      { key: 'retries', type: 'number', label: 'retries' },
    ],
  },
  {
    kind: 'connection.graphrag',
    family: 'connection',
    label: m.node_conn_graphrag,
    blurb: m.node_conn_graphrag_blurb,
    icon: Network,
    keywords: [
      'graphrag',
      'graph',
      'knowledge graph',
      'entities',
      'relations',
      'neo4j',
      'neptune',
      'kuzu',
      'memgraph',
      'ontology',
    ],
    summaryKey: 'endpoint',
    fields: [
      {
        key: 'provider',
        type: 'select',
        label: 'provider',
        // Neptune with IAM signs its requests, which is not a header — put a
        // gateway that signs in front of it and use `custom`.
        options: ['custom', 'neo4j', 'neptune'],
      },
      {
        key: 'endpoint',
        type: 'text',
        label: 'endpoint',
        placeholder: 'https://graphrag.internal/query',
      },
      { key: 'database', type: 'text', label: 'database', placeholder: 'neo4j' },
      { key: 'credentials', type: 'secret', label: 'credentials' },
      {
        key: 'query',
        type: 'text',
        label: 'query',
        placeholder: '{{input.question}}',
      },
      {
        key: 'entity',
        type: 'text',
        label: 'entity',
        placeholder: '{{input.customer_id}}',
      },
      { key: 'hops', type: 'number', label: 'hops' },
      { key: 'top_k', type: 'number', label: 'top_k' },
      // The Cypher or openCypher statement; `{{query}}` renders inside it.
      { key: 'body', type: 'textarea', label: 'body' },
      {
        key: 'filters',
        type: 'textarea',
        label: 'filters',
        placeholder: 'jurisdiction: EU',
      },
      { key: 'timeout_ms', type: 'number', label: 'timeout_ms' },
      { key: 'retries', type: 'number', label: 'retries' },
    ],
  },
  {
    kind: 'connection.slack',
    family: 'connection',
    label: m.node_conn_slack,
    blurb: m.node_conn_slack_blurb,
    icon: MessageSquare,
    keywords: ['slack', 'message', 'notify', 'channel', 'chat'],
    summaryKey: 'channel',
    fields: [
      { key: 'token', type: 'secret', label: 'token' },
      {
        key: 'channel',
        type: 'text',
        label: 'channel',
        placeholder: '#hiring-ops',
      },
      { key: 'text', type: 'textarea', label: 'text' },
    ],
  },
  {
    kind: 'connection.email',
    family: 'connection',
    label: m.node_conn_email,
    blurb: m.node_conn_email_blurb,
    icon: Mail,
    keywords: ['email', 'mail', 'resend', 'notify', 'send'],
    summaryKey: 'to',
    fields: [
      {
        key: 'to',
        type: 'text',
        label: 'to',
        placeholder: '{{application.email}}',
      },
      { key: 'subject', type: 'text', label: 'subject' },
      { key: 'template', type: 'text', label: 'template' },
    ],
  },
  {
    kind: 'connection.sheets',
    family: 'connection',
    label: m.node_conn_sheets,
    blurb: m.node_conn_sheets_blurb,
    icon: Table2,
    keywords: ['sheets', 'google', 'spreadsheet', 'row', 'append'],
    summaryKey: 'range',
    fields: [
      { key: 'credentials', type: 'secret', label: 'credentials' },
      { key: 'spreadsheet_id', type: 'text', label: 'spreadsheet_id' },
      { key: 'range', type: 'text', label: 'range', placeholder: 'Ledger!A1' },
      {
        key: 'mode',
        type: 'select',
        label: 'mode',
        options: ['append', 'update', 'read'],
      },
    ],
  },

  /* --------------------------------------------------------------- model */
  {
    kind: 'model.llm',
    family: 'model',
    label: m.node_model_llm,
    blurb: m.node_model_llm_blurb,
    icon: Sparkles,
    keywords: [
      'llm',
      'model',
      'prompt',
      'completion',
      'claude',
      'anthropic',
      'gpt',
      'openai',
      'gemini',
      'google',
      'groq',
      'ollama',
      'local',
      'mistral',
      'ai',
    ],
    summaryKey: 'model',
    fields: [
      {
        key: 'provider',
        type: 'select',
        label: 'provider',
        options: PROVIDERS,
        help: m.field_help_provider(),
      },
      {
        key: 'model',
        type: 'text',
        label: 'model',
        placeholder: 'claude-sonnet-5',
        help: m.field_help_model(),
      },
      {
        key: 'base_url',
        type: 'text',
        label: 'base_url',
        placeholder: 'http://localhost:11434/v1',
        help: m.field_help_baseurl(),
      },
      { key: 'credentials', type: 'secret', label: 'credentials' },
      { key: 'system', type: 'textarea', label: 'system' },
      { key: 'prompt', type: 'textarea', label: 'prompt' },
      { key: 'max_tokens', type: 'number', label: 'max_tokens' },
      { key: 'temperature', type: 'number', label: 'temperature' },
    ],
  },
  {
    kind: 'model.embed',
    family: 'model',
    label: m.node_model_embed,
    blurb: m.node_model_embed_blurb,
    icon: Braces,
    keywords: ['embed', 'embedding', 'vector', 'index', 'ingest'],
    summaryKey: 'model',
    fields: [
      {
        key: 'provider',
        type: 'select',
        label: 'provider',
        options: PROVIDERS,
      },
      { key: 'model', type: 'text', label: 'model', placeholder: 'voyage-3' },
      {
        key: 'base_url',
        type: 'text',
        label: 'base_url',
        help: m.field_help_baseurl(),
      },
      { key: 'credentials', type: 'secret', label: 'credentials' },
      {
        key: 'input',
        type: 'text',
        label: 'input',
        placeholder: '{{document.text}}',
      },
    ],
  },
  {
    kind: 'model.agent',
    family: 'model',
    label: m.node_model_agent,
    blurb: m.node_model_agent_blurb,
    icon: Bot,
    keywords: ['agent', 'tools', 'loop', 'autonomous', 'react'],
    summaryKey: 'model',
    fields: [
      {
        key: 'provider',
        type: 'select',
        label: 'provider',
        options: PROVIDERS,
      },
      {
        key: 'model',
        type: 'text',
        label: 'model',
        placeholder: 'claude-sonnet-5',
      },
      {
        key: 'base_url',
        type: 'text',
        label: 'base_url',
        help: m.field_help_baseurl(),
      },
      { key: 'credentials', type: 'secret', label: 'credentials' },
      { key: 'system', type: 'textarea', label: 'system' },
      {
        key: 'tools',
        type: 'nodes',
        label: 'tools',
        help: m.field_help_tools(),
      },
      { key: 'max_iterations', type: 'number', label: 'max_iterations' },
      {
        key: 'budget_usd',
        type: 'number',
        label: 'budget_usd',
        help: m.field_help_budget(),
      },
    ],
  },

  /* ------------------------------------------------ protocol connections */
  {
    kind: 'connection.sftp',
    family: 'connection',
    label: m.node_conn_sftp,
    blurb: m.node_conn_sftp_blurb,
    icon: FolderTree,
    keywords: ['sftp', 'ftp', 'ftps', 'file', 'transfer', 'upload', 'download'],
    summaryKey: 'path',
    fields: [
      {
        key: 'protocol',
        type: 'select',
        label: 'protocol',
        options: ['sftp', 'ftps', 'ftp'],
      },
      {
        key: 'host',
        type: 'text',
        label: 'host',
        placeholder: 'files.example.com',
      },
      { key: 'port', type: 'number', label: 'port' },
      { key: 'username', type: 'text', label: 'username' },
      { key: 'credentials', type: 'secret', label: 'credentials' },
      {
        key: 'path',
        type: 'text',
        label: 'path',
        placeholder: '/inbound/*.csv',
      },
      {
        key: 'mode',
        type: 'select',
        label: 'mode',
        options: ['download', 'upload', 'list'],
      },
    ],
  },
  {
    kind: 'connection.s3',
    family: 'connection',
    label: m.node_conn_s3,
    blurb: m.node_conn_s3_blurb,
    icon: Boxes,
    keywords: [
      's3',
      'r2',
      'bucket',
      'object',
      'storage',
      'blob',
      'minio',
      'gcs',
      'google cloud storage',
      'azure',
      'aws',
    ],
    summaryKey: 'bucket',
    fields: [
      {
        key: 'provider',
        type: 'select',
        label: 'provider',
        options: [
          'aws_s3',
          'cloudflare_r2',
          'minio',
          'google_cloud_storage',
          'azure_blob',
          's3_compatible',
        ],
      },
      {
        key: 'endpoint',
        type: 'text',
        label: 'endpoint',
        placeholder: 'https://s3.eu-west-1.amazonaws.com',
        help: m.field_help_endpoint(),
      },
      {
        key: 'region',
        type: 'text',
        label: 'region',
        placeholder: 'eu-west-1',
      },
      { key: 'bucket', type: 'text', label: 'bucket' },
      {
        key: 'key',
        type: 'text',
        label: 'key',
        placeholder: 'exports/{{run.id}}.jsonl',
      },
      { key: 'credentials', type: 'secret', label: 'credentials' },
      {
        key: 'mode',
        type: 'select',
        label: 'mode',
        options: ['get', 'put', 'list', 'delete'],
      },
    ],
  },

  /* ------------------------------------------------------- integrations */
  {
    kind: 'integration.salesforce',
    family: 'integration',
    label: m.node_int_salesforce,
    blurb: m.node_int_salesforce_blurb,
    icon: Cloud,
    keywords: ['salesforce', 'crm', 'soql', 'lead', 'opportunity', 'account', 'sfdc'],
    summaryKey: 'object',
    fields: [
      { key: 'credentials', type: 'secret', label: 'credentials' },
      { key: 'object', type: 'text', label: 'object', placeholder: 'Lead' },
      {
        key: 'action',
        type: 'select',
        label: 'action',
        options: ['query', 'create', 'update', 'upsert'],
      },
      { key: 'soql', type: 'code', label: 'soql' },
    ],
  },
  {
    kind: 'integration.hubspot',
    family: 'integration',
    label: m.node_int_hubspot,
    blurb: m.node_int_hubspot_blurb,
    icon: Contact,
    keywords: ['hubspot', 'crm', 'contact', 'deal', 'marketing'],
    summaryKey: 'object',
    fields: [
      { key: 'credentials', type: 'secret', label: 'credentials' },
      {
        key: 'object',
        type: 'select',
        label: 'object',
        options: ['contacts', 'companies', 'deals', 'tickets'],
      },
      {
        key: 'action',
        type: 'select',
        label: 'action',
        options: ['list', 'create', 'update', 'search'],
      },
    ],
  },
  {
    kind: 'integration.stripe',
    family: 'integration',
    label: m.node_int_stripe,
    blurb: m.node_int_stripe_blurb,
    icon: CreditCard,
    keywords: ['stripe', 'payment', 'invoice', 'billing', 'subscription', 'charge'],
    summaryKey: 'resource',
    fields: [
      { key: 'credentials', type: 'secret', label: 'credentials' },
      {
        key: 'resource',
        type: 'select',
        label: 'resource',
        options: ['customers', 'invoices', 'subscriptions', 'charges'],
      },
      {
        key: 'action',
        type: 'select',
        label: 'action',
        options: ['list', 'retrieve', 'create'],
      },
    ],
  },
  {
    kind: 'integration.github',
    family: 'integration',
    label: m.node_int_github,
    blurb: m.node_int_github_blurb,
    icon: GitPullRequest,
    keywords: ['github', 'git', 'repo', 'issue', 'pull request', 'pr', 'release', 'actions'],
    summaryKey: 'repo',
    fields: [
      { key: 'credentials', type: 'secret', label: 'credentials' },
      {
        key: 'repo',
        type: 'text',
        label: 'repo',
        placeholder: 'org/repository',
      },
      {
        key: 'resource',
        type: 'select',
        label: 'resource',
        options: ['issues', 'pull_requests', 'commits', 'releases', 'workflows'],
      },
      {
        key: 'action',
        type: 'select',
        label: 'action',
        options: ['list', 'create', 'comment', 'close'],
      },
    ],
  },
  {
    kind: 'integration.gitlab',
    family: 'integration',
    label: m.node_int_gitlab,
    blurb: m.node_int_gitlab_blurb,
    icon: GitFork,
    keywords: ['gitlab', 'git', 'merge request', 'mr', 'pipeline', 'issue'],
    summaryKey: 'project',
    fields: [
      { key: 'credentials', type: 'secret', label: 'credentials' },
      {
        key: 'project',
        type: 'text',
        label: 'project',
        placeholder: 'group/project',
      },
      {
        key: 'resource',
        type: 'select',
        label: 'resource',
        options: ['issues', 'merge_requests', 'pipelines'],
      },
      {
        key: 'action',
        type: 'select',
        label: 'action',
        options: ['list', 'create', 'comment', 'close'],
      },
    ],
  },
  {
    kind: 'integration.bitbucket',
    family: 'integration',
    label: m.node_int_bitbucket,
    blurb: m.node_int_bitbucket_blurb,
    icon: GitCommitHorizontal,
    keywords: ['bitbucket', 'git', 'pull request', 'pipeline', 'atlassian'],
    summaryKey: 'repo',
    fields: [
      { key: 'credentials', type: 'secret', label: 'credentials' },
      { key: 'workspace', type: 'text', label: 'workspace' },
      { key: 'repo', type: 'text', label: 'repo' },
      {
        key: 'resource',
        type: 'select',
        label: 'resource',
        options: ['issues', 'pullrequests', 'pipelines'],
      },
      {
        key: 'action',
        type: 'select',
        label: 'action',
        options: ['list', 'create', 'comment'],
      },
    ],
  },
  {
    kind: 'integration.jira',
    family: 'integration',
    label: m.node_int_jira,
    blurb: m.node_int_jira_blurb,
    icon: SquareKanban,
    keywords: ['jira', 'atlassian', 'ticket', 'issue', 'sprint', 'jql', 'board'],
    summaryKey: 'project',
    fields: [
      { key: 'credentials', type: 'secret', label: 'credentials' },
      {
        key: 'site',
        type: 'text',
        label: 'site',
        placeholder: 'yourteam.atlassian.net',
      },
      { key: 'project', type: 'text', label: 'project', placeholder: 'OPS' },
      {
        key: 'action',
        type: 'select',
        label: 'action',
        options: ['search', 'create', 'transition', 'comment'],
      },
      {
        key: 'jql',
        type: 'text',
        label: 'jql',
        placeholder: 'status = "In Review"',
      },
    ],
  },
  {
    kind: 'integration.linear',
    family: 'integration',
    label: m.node_int_linear,
    blurb: m.node_int_linear_blurb,
    icon: ListTodo,
    keywords: ['linear', 'issue', 'ticket', 'cycle', 'project', 'engineering'],
    summaryKey: 'team',
    fields: [
      { key: 'credentials', type: 'secret', label: 'credentials' },
      { key: 'team', type: 'text', label: 'team', placeholder: 'ENG' },
      {
        key: 'action',
        type: 'select',
        label: 'action',
        options: ['search', 'create_issue', 'update_issue', 'comment'],
      },
    ],
  },
  {
    kind: 'integration.trello',
    family: 'integration',
    label: m.node_int_trello,
    blurb: m.node_int_trello_blurb,
    icon: Columns3,
    keywords: ['trello', 'board', 'card', 'list', 'kanban'],
    summaryKey: 'board',
    fields: [
      { key: 'credentials', type: 'secret', label: 'credentials' },
      { key: 'board', type: 'text', label: 'board' },
      { key: 'list', type: 'text', label: 'list' },
      {
        key: 'action',
        type: 'select',
        label: 'action',
        options: ['create_card', 'move_card', 'comment'],
      },
    ],
  },
  {
    kind: 'integration.notion',
    family: 'integration',
    label: m.node_int_notion,
    blurb: m.node_int_notion_blurb,
    icon: NotebookText,
    keywords: ['notion', 'database', 'page', 'wiki', 'docs'],
    summaryKey: 'database_id',
    fields: [
      { key: 'credentials', type: 'secret', label: 'credentials' },
      { key: 'database_id', type: 'text', label: 'database_id' },
      {
        key: 'action',
        type: 'select',
        label: 'action',
        options: ['query', 'create_page', 'update_page'],
      },
    ],
  },
  {
    kind: 'integration.zendesk',
    family: 'integration',
    label: m.node_int_zendesk,
    blurb: m.node_int_zendesk_blurb,
    icon: Ticket,
    keywords: ['zendesk', 'support', 'ticket', 'helpdesk', 'customer'],
    summaryKey: 'subdomain',
    fields: [
      { key: 'credentials', type: 'secret', label: 'credentials' },
      { key: 'subdomain', type: 'text', label: 'subdomain' },
      {
        key: 'action',
        type: 'select',
        label: 'action',
        options: ['search', 'create_ticket', 'update_ticket', 'comment'],
      },
    ],
  },

  {
    kind: 'integration.gmail',
    family: 'integration',
    label: m.node_int_gmail,
    blurb: m.node_int_gmail_blurb,
    icon: Mail,
    keywords: ['gmail', 'google', 'email', 'send', 'reply', 'draft', 'label'],
    summaryKey: 'action',
    fields: [
      { key: 'credentials', type: 'secret', label: 'credentials' },
      {
        key: 'action',
        type: 'select',
        label: 'action',
        options: ['send', 'reply', 'draft', 'label', 'search'],
      },
      { key: 'to', type: 'text', label: 'to' },
      { key: 'subject', type: 'text', label: 'subject' },
      { key: 'body', type: 'textarea', label: 'body' },
    ],
  },
  {
    kind: 'integration.outlook',
    family: 'integration',
    label: m.node_int_outlook,
    blurb: m.node_int_outlook_blurb,
    icon: Mail,
    keywords: ['outlook', 'microsoft', 'office', 'exchange', 'email', 'send', 'calendar'],
    summaryKey: 'action',
    fields: [
      { key: 'credentials', type: 'secret', label: 'credentials' },
      {
        key: 'action',
        type: 'select',
        label: 'action',
        options: ['send', 'reply', 'draft', 'search'],
      },
      { key: 'to', type: 'text', label: 'to' },
      { key: 'subject', type: 'text', label: 'subject' },
      { key: 'body', type: 'textarea', label: 'body' },
    ],
  },
  {
    kind: 'integration.teams',
    family: 'integration',
    label: m.node_int_teams,
    blurb: m.node_int_teams_blurb,
    icon: Users,
    keywords: ['teams', 'microsoft', 'chat', 'channel', 'message', 'notify'],
    summaryKey: 'channel',
    fields: [
      { key: 'credentials', type: 'secret', label: 'credentials' },
      { key: 'team', type: 'text', label: 'team' },
      { key: 'channel', type: 'text', label: 'channel' },
      { key: 'text', type: 'textarea', label: 'text' },
    ],
  },
  {
    kind: 'integration.telegram',
    family: 'integration',
    label: m.node_int_telegram,
    blurb: m.node_int_telegram_blurb,
    icon: Send,
    keywords: ['telegram', 'bot', 'chat', 'message', 'notify'],
    summaryKey: 'chat_id',
    fields: [
      { key: 'credentials', type: 'secret', label: 'credentials' },
      { key: 'chat_id', type: 'text', label: 'chat_id' },
      { key: 'text', type: 'textarea', label: 'text' },
      {
        key: 'parse_mode',
        type: 'select',
        label: 'parse_mode',
        options: ['plain', 'markdown', 'html'],
      },
    ],
  },
  {
    kind: 'integration.whatsapp',
    family: 'integration',
    label: m.node_int_whatsapp,
    blurb: m.node_int_whatsapp_blurb,
    icon: Phone,
    keywords: ['whatsapp', 'meta', 'sms', 'message', 'template', 'notify'],
    summaryKey: 'to',
    fields: [
      { key: 'credentials', type: 'secret', label: 'credentials' },
      { key: 'phone_number_id', type: 'text', label: 'phone_number_id' },
      { key: 'to', type: 'text', label: 'to', placeholder: '+34600000000' },
      {
        key: 'template',
        type: 'text',
        label: 'template',
        help: m.field_help_whatsapp(),
      },
      { key: 'text', type: 'textarea', label: 'text' },
    ],
  },
  {
    kind: 'integration.typeform',
    family: 'integration',
    label: m.node_int_typeform,
    blurb: m.node_int_typeform_blurb,
    icon: ClipboardList,
    keywords: ['typeform', 'form', 'survey', 'responses', 'answers'],
    summaryKey: 'form_id',
    fields: [
      { key: 'credentials', type: 'secret', label: 'credentials' },
      { key: 'form_id', type: 'text', label: 'form_id' },
      {
        key: 'action',
        type: 'select',
        label: 'action',
        options: ['list_responses', 'get_response'],
      },
    ],
  },

  /* -------------------------------------------------- email & marketing */
  {
    kind: 'integration.resend',
    family: 'integration',
    label: m.node_int_resend,
    blurb: m.node_int_resend_blurb,
    icon: Send,
    keywords: ['resend', 'email', 'transactional', 'send', 'template'],
    summaryKey: 'to',
    fields: [
      { key: 'credentials', type: 'secret', label: 'credentials' },
      { key: 'from', type: 'text', label: 'from' },
      { key: 'to', type: 'text', label: 'to' },
      { key: 'subject', type: 'text', label: 'subject' },
      { key: 'html', type: 'textarea', label: 'html' },
    ],
  },
  {
    kind: 'integration.brevo',
    family: 'integration',
    label: m.node_int_brevo,
    blurb: m.node_int_brevo_blurb,
    icon: Send,
    keywords: ['brevo', 'sendinblue', 'email', 'sms', 'campaign', 'contact'],
    summaryKey: 'action',
    fields: [
      { key: 'credentials', type: 'secret', label: 'credentials' },
      {
        key: 'action',
        type: 'select',
        label: 'action',
        options: ['send_email', 'send_sms', 'upsert_contact', 'add_to_list'],
      },
      { key: 'to', type: 'text', label: 'to' },
      { key: 'template_id', type: 'text', label: 'template_id' },
    ],
  },
  {
    kind: 'integration.marketing_cloud',
    family: 'integration',
    label: m.node_int_marketing_cloud,
    blurb: m.node_int_marketing_cloud_blurb,
    icon: Megaphone,
    keywords: ['marketing cloud', 'salesforce', 'sfmc', 'journey', 'campaign', 'data extension'],
    summaryKey: 'action',
    fields: [
      { key: 'credentials', type: 'secret', label: 'credentials' },
      { key: 'subdomain', type: 'text', label: 'subdomain' },
      {
        key: 'action',
        type: 'select',
        label: 'action',
        options: ['trigger_journey', 'upsert_data_extension', 'send_email'],
      },
      {
        key: 'key',
        type: 'text',
        label: 'key',
        placeholder: 'journey or data extension key',
      },
    ],
  },
  {
    kind: 'integration.mailchimp',
    family: 'integration',
    label: m.node_int_mailchimp,
    blurb: m.node_int_mailchimp_blurb,
    icon: Megaphone,
    keywords: ['mailchimp', 'newsletter', 'audience', 'campaign', 'list', 'marketing'],
    summaryKey: 'action',
    fields: [
      { key: 'credentials', type: 'secret', label: 'credentials' },
      { key: 'list_id', type: 'text', label: 'list_id' },
      {
        key: 'action',
        type: 'select',
        label: 'action',
        options: ['upsert_member', 'tag_member', 'unsubscribe', 'send_campaign'],
      },
    ],
  },
  {
    kind: 'integration.klaviyo',
    family: 'integration',
    label: m.node_int_klaviyo,
    blurb: m.node_int_klaviyo_blurb,
    icon: Megaphone,
    keywords: ['klaviyo', 'ecommerce', 'profile', 'event', 'flow', 'marketing'],
    summaryKey: 'action',
    fields: [
      { key: 'credentials', type: 'secret', label: 'credentials' },
      {
        key: 'action',
        type: 'select',
        label: 'action',
        options: ['track_event', 'upsert_profile', 'subscribe', 'unsubscribe'],
      },
      { key: 'metric', type: 'text', label: 'metric' },
    ],
  },
  {
    kind: 'integration.braze',
    family: 'integration',
    label: m.node_int_braze,
    blurb: m.node_int_braze_blurb,
    icon: Megaphone,
    keywords: ['braze', 'canvas', 'campaign', 'push', 'engagement', 'marketing'],
    summaryKey: 'action',
    fields: [
      { key: 'credentials', type: 'secret', label: 'credentials' },
      {
        key: 'endpoint',
        type: 'text',
        label: 'endpoint',
        placeholder: 'https://rest.fra-01.braze.eu',
      },
      {
        key: 'action',
        type: 'select',
        label: 'action',
        options: ['track_user', 'trigger_campaign', 'trigger_canvas'],
      },
    ],
  },

  /* ---------------------------------------------------------- validation */
  {
    kind: 'validate.schema',
    family: 'validate',
    label: m.node_val_schema,
    blurb: m.node_val_schema_blurb,
    icon: SquareCheckBig,
    keywords: ['schema', 'json schema', 'validate', 'contract', 'shape', 'input', 'output'],
    summaryKey: 'target',
    outputs: ['valid', 'invalid'],
    fields: [
      {
        key: 'target',
        type: 'select',
        label: 'target',
        options: ['input', 'output'],
      },
      {
        key: 'schema',
        type: 'code',
        label: 'schema',
        help: m.field_help_schema(),
      },
      {
        key: 'on_invalid',
        type: 'select',
        label: 'on_invalid',
        options: ['fail_run', 'route', 'coerce'],
      },
    ],
  },
  {
    kind: 'validate.regex',
    family: 'validate',
    label: m.node_val_regex,
    blurb: m.node_val_regex_blurb,
    icon: Regex,
    keywords: ['regex', 'pattern', 'match', 'format', 'validate'],
    summaryKey: 'pattern',
    outputs: ['valid', 'invalid'],
    fields: [
      {
        key: 'field',
        type: 'text',
        label: 'field',
        placeholder: '{{input.email}}',
      },
      { key: 'pattern', type: 'text', label: 'pattern' },
      {
        key: 'on_invalid',
        type: 'select',
        label: 'on_invalid',
        options: ['fail_run', 'route'],
      },
    ],
  },
  {
    kind: 'validate.pii',
    family: 'validate',
    label: m.node_val_pii,
    blurb: m.node_val_pii_blurb,
    icon: ScanEye,
    keywords: ['pii', 'gdpr', 'personal data', 'redact', 'privacy', 'anonymise', 'sensitive'],
    summaryKey: 'action',
    fields: [
      {
        key: 'entities',
        type: 'list',
        label: 'entities',
        help: m.field_help_pii(),
      },
      {
        key: 'action',
        type: 'select',
        label: 'action',
        options: ['redact', 'hash', 'block', 'flag'],
      },
      { key: 'locales', type: 'list', label: 'locales' },
    ],
  },
  {
    kind: 'validate.guard',
    family: 'validate',
    label: m.node_val_guard,
    blurb: m.node_val_guard_blurb,
    icon: BadgeCheck,
    keywords: ['guard', 'output', 'safety', 'grounded', 'hallucination', 'toxicity', 'allowlist'],
    summaryKey: 'checks',
    outputs: ['pass', 'fail'],
    fields: [
      {
        key: 'checks',
        type: 'list',
        label: 'checks',
        help: m.field_help_guard(),
      },
      { key: 'deny_patterns', type: 'list', label: 'deny_patterns' },
      { key: 'min_confidence', type: 'number', label: 'min_confidence' },
      {
        key: 'on_fail',
        type: 'select',
        label: 'on_fail',
        options: ['fail_run', 'route', 'retry', 'escalate'],
      },
    ],
  },
  {
    kind: 'validate.assert',
    family: 'validate',
    label: m.node_val_assert,
    blurb: m.node_val_assert_blurb,
    icon: SquareCheckBig,
    keywords: ['assert', 'expect', 'invariant', 'test', 'check'],
    summaryKey: 'expression',
    fields: [
      {
        key: 'expression',
        type: 'text',
        label: 'expression',
        placeholder: 'output.score >= 0 && output.score <= 100',
      },
      { key: 'message', type: 'text', label: 'message' },
      {
        key: 'severity',
        type: 'select',
        label: 'severity',
        options: ['error', 'warning'],
        help: m.field_help_severity(),
      },
    ],
  },

  /* ------------------------------------------- governance and oversight */
  {
    kind: 'oversight.hotl',
    family: 'oversight',
    label: m.node_ov_hotl,
    blurb: m.node_ov_hotl_blurb,
    icon: Eye,
    keywords: [
      'hotl',
      'human on the loop',
      'monitor',
      'observe',
      'intervene',
      'article 14',
      'oversight',
    ],
    summaryKey: 'notify',
    fields: [
      {
        key: 'notify',
        type: 'text',
        label: 'notify',
        placeholder: 'ops@example.com',
      },
      {
        key: 'intervene_window',
        type: 'text',
        label: 'intervene_window',
        placeholder: '5m',
        help: m.field_help_hotl(),
      },
      { key: 'auto_proceed', type: 'boolean', label: 'auto_proceed' },
    ],
  },
  {
    kind: 'oversight.hic',
    family: 'oversight',
    label: m.node_ov_hic,
    blurb: m.node_ov_hic_blurb,
    icon: Gavel,
    keywords: ['hic', 'human in command', 'authority', 'override', 'article 14', 'accountable'],
    summaryKey: 'authority',
    fields: [
      {
        key: 'authority',
        type: 'text',
        label: 'authority',
        placeholder: 'head-of-risk@example.com',
      },
      {
        key: 'scope',
        type: 'select',
        label: 'scope',
        options: ['workflow', 'environment', 'org'],
      },
      {
        key: 'requires_justification',
        type: 'boolean',
        label: 'requires_justification',
      },
    ],
  },
  {
    kind: 'oversight.killswitch',
    family: 'oversight',
    label: m.node_ov_kill,
    blurb: m.node_ov_kill_blurb,
    icon: Ban,
    keywords: ['kill switch', 'stop', 'halt', 'emergency', 'drain', 'article 14', 'shutdown'],
    summaryKey: 'scope',
    fields: [
      {
        key: 'scope',
        type: 'select',
        label: 'scope',
        options: ['workflow', 'environment', 'org'],
      },
      {
        key: 'trigger',
        type: 'text',
        label: 'trigger',
        placeholder: 'error_rate > 0.2',
      },
      {
        key: 'drain',
        type: 'boolean',
        label: 'drain',
        help: m.field_help_kill(),
      },
      {
        key: 'rearm',
        type: 'select',
        label: 'rearm',
        options: ['two_step_with_reason', 'manual'],
      },
    ],
  },
  {
    kind: 'oversight.constraint',
    family: 'oversight',
    label: m.node_ov_constraint,
    blurb: m.node_ov_constraint_blurb,
    icon: ShieldAlert,
    keywords: [
      'harness',
      'constraint',
      'agent',
      'allowlist',
      'budget',
      'guardrail',
      'policy',
      'tools',
    ],
    summaryKey: 'applies_to',
    fields: [
      {
        key: 'applies_to',
        type: 'text',
        label: 'applies_to',
        placeholder: 'screen',
        help: m.field_help_constraint(),
      },
      { key: 'allowed_tools', type: 'nodes', label: 'allowed_tools' },
      { key: 'denied_tools', type: 'nodes', label: 'denied_tools' },
      { key: 'max_iterations', type: 'number', label: 'max_iterations' },
      { key: 'budget_usd', type: 'number', label: 'budget_usd' },
      { key: 'stop_conditions', type: 'list', label: 'stop_conditions' },
    ],
  },
  {
    kind: 'oversight.transparency',
    family: 'oversight',
    label: m.node_ov_transparency,
    blurb: m.node_ov_transparency_blurb,
    icon: Megaphone,
    keywords: ['transparency', 'disclosure', 'article 50', 'inform', 'ai disclosure', 'notice'],
    summaryKey: 'channel',
    fields: [
      { key: 'channel', type: 'text', label: 'channel' },
      {
        key: 'notice',
        type: 'textarea',
        label: 'notice',
        help: m.field_help_transparency(),
      },
      { key: 'record_ack', type: 'boolean', label: 'record_ack' },
    ],
  },
  {
    kind: 'oversight.risk_log',
    family: 'oversight',
    label: m.node_ov_risk,
    blurb: m.node_ov_risk_blurb,
    icon: BookLock,
    keywords: [
      'risk',
      'register',
      'article 9',
      'article 12',
      'record keeping',
      'incident',
      'log',
      'compliance',
    ],
    summaryKey: 'category',
    fields: [
      {
        key: 'category',
        type: 'select',
        label: 'category',
        options: ['risk_identified', 'mitigation_applied', 'incident', 'substantial_modification'],
      },
      {
        key: 'severity',
        type: 'select',
        label: 'severity',
        options: ['low', 'medium', 'high', 'critical'],
      },
      { key: 'note', type: 'textarea', label: 'note' },
      {
        key: 'reference',
        type: 'text',
        label: 'reference',
        placeholder: 'RR-2026-014',
      },
    ],
  },

  /* ----------------------------------------------------------- oversight */
  {
    kind: 'approval',
    family: 'oversight',
    label: m.node_approval,
    blurb: m.node_approval_blurb,
    icon: ShieldQuestion,
    keywords: ['approval', 'human', 'review', 'gate', 'sign-off', 'oversight'],
    summaryKey: 'question',
    fields: [
      {
        key: 'assignee',
        type: 'text',
        label: 'assignee',
        placeholder: 'recruiting@example.com',
      },
      { key: 'question', type: 'text', label: 'question' },
      {
        key: 'timeout_hours',
        type: 'number',
        label: 'timeout_hours',
        help: m.field_help_approval(),
      },
    ],
  },
]

/* Every node that executes answers the same four questions, whatever it does:
   what its result is called downstream, what happens when it throws, how many
   times to try, and when to give up. Writing those onto each of the fifty-odd
   kinds by hand would guarantee they drift, so they are appended once here and
   any kind that already declares one keeps its own. */
const COMMON_FIELDS: FieldSpec[] = [
  {
    key: 'output_as',
    type: 'text',
    label: 'output_as',
    placeholder: 'step_output',
    help: m.field_help_output_as(),
  },
  {
    key: 'on_error',
    type: 'select',
    label: 'on_error',
    options: ['fail_run', 'retry', 'continue', 'route'],
    help: m.field_help_on_error(),
  },
  { key: 'retries', type: 'number', label: 'retries' },
  {
    key: 'timeout_ms',
    type: 'number',
    label: 'timeout_ms',
    help: m.field_help_timeout(),
  },
]

/* Triggers start a run rather than execute inside one, and oversight nodes are
   governance controls whose failure behaviour is not the operator's to choose. */
const EXECUTING_FAMILIES: NodeFamily[] = [
  'logic',
  'code',
  'model',
  'connection',
  'integration',
  'validate',
]

for (const spec of KINDS) {
  if (!EXECUTING_FAMILIES.includes(spec.family)) continue
  const declared = new Set(spec.fields.map((f) => f.key))
  spec.fields = [...spec.fields, ...COMMON_FIELDS.filter((f) => !declared.has(f.key))]
}

export const SPEC = new Map(KINDS.map((k) => [k.kind, k]))

/** Sensible starting config, derived from the field list rather than duplicated. */
export function defaultConfig(kind: NodeKind): Record<string, unknown> {
  const spec = SPEC.get(kind)
  if (!spec) return {}
  const out: Record<string, unknown> = {}
  for (const f of spec.fields) {
    if (f.type === 'boolean') out[f.key] = false
    else if (f.type === 'number') out[f.key] = DEFAULT_NUMBERS[f.key] ?? 0
    else if (f.type === 'list') out[f.key] = []
    else if (f.type === 'select') out[f.key] = f.options?.[0] ?? ''
    else if (f.type === 'code') out[f.key] = DEFAULT_SOURCE[spec.kind] ?? ''
    // A placeholder is a hint. Seeding it as a value would put example data
    // into the definition hash and into the YAML the user commits.
    else out[f.key] = ''
  }
  return out
}

const DEFAULT_NUMBERS: Record<string, number> = {
  port: 22,
  timeout_ms: 8000,
  retries: 2,
  max_tokens: 2048,
  temperature: 0,
  max_iterations: 6,
  concurrency: 1,
  budget_usd: 0.5,
  top_k: 8,
  min_score: 0.7,
  memory_mb: 128,
  timeout_hours: 48,
  min_confidence: 0.8,
}

const DEFAULT_SOURCE: Partial<Record<NodeKind, string>> = {
  'code.custom': 'return input;',
  'connection.sql': 'select 1;',
  'validate.schema': '{\n  "type": "object",\n  "required": ["score"]\n}',
  'integration.salesforce': "SELECT Id, Email FROM Lead WHERE Status = 'Open'",
}

export const FAMILIES: NodeFamily[] = [
  'trigger',
  'logic',
  'code',
  'model',
  'connection',
  'integration',
  'validate',
  'oversight',
]

export const FAMILY_LABEL: Record<NodeFamily, () => string> = {
  trigger: m.editor_family_trigger,
  logic: m.editor_family_logic,
  code: m.editor_family_code,
  connection: m.editor_family_connection,
  integration: m.editor_family_integration,
  validate: m.editor_family_validate,
  model: m.editor_family_model,
  oversight: m.editor_family_oversight,
}

/* Family is encoded as a step on the copper/bone ramp, never as a new hue:
   verdigris and vermillion belong to check results and nothing else. */
export const FAMILY_RULE: Record<NodeFamily, string> = {
  trigger: 'bg-copper',
  model: 'bg-copper-bright',
  oversight: 'bg-copper-deep',
  connection: 'bg-bone-dim',
  integration: 'bg-bone-dim',
  validate: 'bg-copper-deep',
  code: 'bg-bone',
  logic: 'bg-rule-strong',
}

export const FAMILY_TEXT: Record<NodeFamily, string> = {
  trigger: 'text-copper',
  model: 'text-copper-bright',
  oversight: 'text-copper-deep',
  connection: 'text-bone-dim',
  integration: 'text-bone-dim',
  validate: 'text-copper-deep',
  code: 'text-bone',
  logic: 'text-bone-faint',
}

/** Ranked substring search over label, kind and keywords. */
export function searchKinds(query: string): KindSpec[] {
  const q = query.trim().toLowerCase()
  if (!q) return KINDS
  const scored: { spec: KindSpec; score: number }[] = []
  for (const spec of KINDS) {
    const label = spec.label().toLowerCase()
    const kind = spec.kind.toLowerCase()
    let score = 0
    if (label.startsWith(q)) score = 100
    else if (label.includes(q)) score = 80
    else if (kind.includes(q)) score = 60
    else if (spec.keywords.some((k) => k.startsWith(q))) score = 50
    else if (spec.keywords.some((k) => k.includes(q))) score = 30
    else if (spec.blurb().toLowerCase().includes(q)) score = 10
    if (score > 0) scored.push({ spec, score })
  }
  return scored.sort((a, b) => b.score - a.score).map((s) => s.spec)
}
