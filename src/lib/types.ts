export interface Attachment {
  id: string;
  filename: string;
  original_name: string;
  mime: string;
  size: number;
  url: string;
  is_image: boolean;
  created_at: string;
}

export interface Chat {
  id: string;
  title: string;
  model: string;
  project_id: string | null;
  pinned: boolean;
  last_message_preview: string;
  last_message_at: string;
  created_at: string;
  updated_at: string;
}

export interface ChatMessage {
  id: string;
  chat_id: string;
  role: 'user' | 'assistant';
  content: string;
  model: string | null;
  attachments: Attachment[];
  created_at: string;
}

export interface Project {
  id: string;
  name: string;
  description: string;
  path: string;
  color: string;
  created_at: string;
  updated_at: string;
}

export interface AppSettings {
  user_name: string;
  theme: string;
  accent: string;
  send_with_cmd_enter: boolean;
  execution_mode: string;
  antigravity_cli_path: string;
  antigravity_model: string;
  antigravity_agent: string;
  antigravity_minimal_customizations: boolean;
  antigravity_working_dir: string;
  antigravity_permission_mode: string;
  claude_cli_path: string;
  claude_model: string;
  claude_permission_mode: string;
  claude_minimal_mode: boolean;
}

export interface SearchChatHit {
  id: string;
  title: string;
  project_id: string | null;
  last_message_preview: string;
  updated_at: string;
}

export interface SearchMessageHit {
  id: string;
  chat_id: string;
  chat_title: string;
  role: string;
  snippet: string;
  created_at: string;
}

export interface SearchResults {
  chats: SearchChatHit[];
  messages: SearchMessageHit[];
}

export interface IntegrationCheck {
  id: string;
  name: string;
  available: boolean;
  active_transport: string;
  version: string | null;
  detail: string;
  binary_path: string | null;
}

export interface IntegrationsStatusResponse {
  antigravity: IntegrationCheck;
  claude_code: IntegrationCheck;
}

export interface ProviderModelOption {
  id: string;
  name: string;
  provider: string;
  is_default?: boolean;
}

export interface ProviderModelsGroup {
  provider: string;
  available: boolean;
  source: string;
  current_model_id: string | null;
  models: ProviderModelOption[];
  error: string | null;
}

export interface IntegrationsModelsResponse {
  antigravity: ProviderModelsGroup;
  claude_code: ProviderModelsGroup;
  fetched_at: string;
}

export interface AntigravityQuotaBucket {
  id: string;
  name: string;
  window: string;
  remaining_fraction: number;
  remaining_pct: number;
  used_pct: number;
  reset_time: string | null;
  description: string | null;
}

export interface AntigravityQuotaGroup {
  name: string;
  description: string | null;
  buckets: AntigravityQuotaBucket[];
}

export interface AntigravityUsageResponse {
  available: boolean;
  description: string | null;
  groups: AntigravityQuotaGroup[];
  fetched_at: string;
  error: string | null;
}

export interface PickedFile {
  name: string;
  mime: string;
  size: number;
  base64: string;
}

declare global {
  interface Window {
    clankers?: {
      isElectron: boolean;
      getBackendUrl: () => Promise<string>;
      getAuthToken?: () => Promise<string>;
      openExternal: (url: string) => Promise<void>;
      pickFiles: () => Promise<PickedFile[]>;
      pickDirectory: () => Promise<string | null>;
      copyText: (text: string) => Promise<void>;
      platform: string;
    };
  }
}
