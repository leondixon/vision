import {
  askGrokBot,
  createGrokBot,
  deleteGrokBot,
  getGrokBotConfig,
  listGrokBotRequests,
  listGrokBots,
  startGrokBotTunnel,
  stopGrokBotTunnel,
  updateGrokBot,
  updateGrokBotConfig
} from '../grokBotApi';
import type {
  AskGrokBotRequest,
  CreateGrokBotRequest,
  GrokBot,
  GrokBotConfig,
  GrokBotRequest,
  GrokBotRequestStatus,
  UpdateGrokBotConfigRequest,
  UpdateGrokBotRequest
} from '../types';

const REQUESTS_LIMIT = 20;

/** Shared by Settings → Integrations and the Bots tab so both stay in sync with WS updates. */
class GrokBotStore {
  config = $state<GrokBotConfig | null>(null);
  bots = $state<GrokBot[]>([]);
  requests = $state<GrokBotRequest[]>([]);

  getBot(id: string | null | undefined): GrokBot | undefined {
    return id ? this.bots.find((b) => b.id === id) : undefined;
  }

  async loadConfig(): Promise<GrokBotConfig> {
    this.config = await getGrokBotConfig();
    return this.config;
  }

  async updateConfig(body: UpdateGrokBotConfigRequest): Promise<GrokBotConfig> {
    this.config = await updateGrokBotConfig(body);
    return this.config;
  }

  async startTunnel(): Promise<GrokBotConfig> {
    this.config = await startGrokBotTunnel();
    return this.config;
  }

  async stopTunnel(): Promise<GrokBotConfig> {
    this.config = await stopGrokBotTunnel();
    return this.config;
  }

  async loadBots(): Promise<GrokBot[]> {
    this.bots = await listGrokBots();
    return this.bots;
  }

  async loadRequests(): Promise<GrokBotRequest[]> {
    this.requests = await listGrokBotRequests(REQUESTS_LIMIT);
    return this.requests;
  }

  async createBot(body: CreateGrokBotRequest): Promise<GrokBot> {
    const bot = await createGrokBot(body);
    this.bots = [...this.bots, bot];
    return bot;
  }

  async updateBot(id: string, body: UpdateGrokBotRequest): Promise<GrokBot> {
    const bot = await updateGrokBot(id, body);
    this.bots = this.bots.map((b) => (b.id === id ? bot : b));
    return bot;
  }

  async deleteBot(id: string): Promise<void> {
    await deleteGrokBot(id);
    this.bots = this.bots.filter((b) => b.id !== id);
  }

  async ask(botId: string, body: AskGrokBotRequest): Promise<GrokBotRequest> {
    const request = await askGrokBot(botId, body);
    this.upsertRequest(request);
    return request;
  }

  /** Returns the status the request had before this update, or undefined if it is new. */
  upsertRequest(request: GrokBotRequest): GrokBotRequestStatus | undefined {
    const previous = this.requests.find((r) => r.id === request.id);
    // A WS "completed" event can beat the ask's own HTTP response; never regress to pending.
    if (previous && previous.status !== 'pending' && request.status === 'pending') return previous.status;
    const rest = this.requests.filter((r) => r.id !== request.id);
    this.requests = [request, ...rest]
      .sort((a, b) => b.created_at.localeCompare(a.created_at))
      .slice(0, REQUESTS_LIMIT);
    return previous?.status;
  }
}

export const grokBotStore = new GrokBotStore();
