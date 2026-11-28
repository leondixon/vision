export type BotShape =
  | 'circle'
  | 'cloud'
  | 'square'
  | 'clover'
  | 'flower'
  | 'heart'
  | 'splat'
  | 'droplet'
  | 'bean'
  | 'triangle'
  | 'pentagon'
  | 'star'
  | 'hexagon';

export interface Bot {
  id: string;
  name: string;
  shape: BotShape | string;
  color: string;
  description: string;
  system_prompt: string;
  is_private: boolean;
  pinned: boolean;
  section: string | null;
  hidden: boolean;
  unread_count: number;
  voice: string;
  voice_speed: string;
  language: string;
  computer_status: 'asleep' | 'awake' | string;
  last_message_preview: string;
  last_message_at: string;
  created_at: string;
  updated_at: string;
}

export interface Attachment {
  id: string;
  filename: string;
  original_name: string;
  mime: string;
  size: number;
  url: string;
  is_image: boolean;
  source: 'user' | 'bot' | string;
  created_at: string;
}

export interface CardOption {
  letter: string;
  label: string;
  is_other?: boolean;
}

export interface InteractiveCard {
  question: string;
  options: CardOption[];
  answered_index: number | null;
  dismissed: boolean;
}

export interface Reaction {
  emoji: string;
  count: number;
}

export interface Message {
  id: string;
  bot_id: string;
  role: 'user' | 'assistant';
  content: string;
  reply_to_id: string | null;
  attachments: Attachment[];
  card: InteractiveCard | null;
  reactions: Reaction[];
  request_id: string;
  created_at: string;
}

export interface Routine {
  id: string;
  bot_id: string;
  title: string;
  schedule_label: string;
  prompt: string;
  enabled: boolean;
  interval_minutes: number;
  last_run_at: string | null;
  created_at: string;
}

export interface Skill {
  id: string;
  bot_id: string;
  name: string;
  description: string;
  instructions: string;
  enabled: boolean;
  created_at: string;
}

export interface Connector {
  id: string;
  bot_id: string | null;
  app_id: string;
  name: string;
  subtitle: string;
  category: string;
  icon_key: string;
  connected: boolean;
}

export interface VaultEntry {
  id: string;
  bot_id: string | null;
  label: string;
  url: string;
  username: string;
  password: string;
  created_at: string;
}

export interface AppSettings {
  user_name: string;
  user_email: string;
  user_initials: string;
  theme: string;
  accent: string;
  language: string;
  spellcheck: boolean;
  send_with_cmd_enter: boolean;
  microphone: string;
  hardware_acceleration: boolean;
  execution_mode: string;
  route_traffic: boolean;
  read_texts: boolean;
  send_texts: boolean;
  provider: string;
  model: string;
  api_key: string;
  base_url: string;
  weekly_usage_pct: number;
  messages_sent: number;
}

export interface LibraryResponse {
  private_files: Attachment[];
  bot_files: Attachment[];
}

export interface SearchMessageHit {
  message_id: string;
  bot_id: string;
  bot_name: string;
  bot_shape: string;
  bot_color: string;
  snippet: string;
  created_at: string;
}

export interface SearchResults {
  bots: Bot[];
  messages: SearchMessageHit[];
}

declare global {
  interface Window {
    clankers?: {
      getBackendUrl: () => Promise<string>;
      openNewWindow: (botId?: string) => Promise<boolean>;
      pickFiles: () => Promise<Array<{ name: string; mime: string; size: number; base64: string }>>;
      copyText: (text: string) => Promise<boolean>;
      platform: string;
    };
  }
}
