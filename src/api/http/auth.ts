export interface AuthUser {
  id: string;
  email: string;
  display_name: string;
  created_at: string;
}

interface Session {
  access_token: string;
  refresh_token: string;
  expires_in: number;
  token_type: "bearer";
  user: AuthUser;
}

type Fetch = (input: string, init?: RequestInit) => Promise<Response>;

export class AuthError extends Error {
  readonly status: number;
  constructor(message: string, status: number) {
    super(message);
    this.status = status;
  }
}

function parseSession(value: unknown): Session {
  const session = value as Partial<Session> | null;
  if (!session || typeof session.access_token !== "string" || !session.access_token
    || typeof session.refresh_token !== "string" || !session.refresh_token
    || session.token_type !== "bearer" || typeof session.expires_in !== "number"
    || !Number.isFinite(session.expires_in) || session.expires_in < 1 || session.expires_in > 604800
    || !session.user || typeof session.user.id !== "string" || !session.user.id
    || typeof session.user.email !== "string" || typeof session.user.display_name !== "string"
    || typeof session.user.created_at !== "string") {
    throw new AuthError("登录服务返回了无效会话，请稍后重试。", 502);
  }
  return session as Session;
}

// Tokens live only in this instance. Never persist credentials to browser storage.
export class AuthClient {
  private session: Session | null = null;
  private timer: ReturnType<typeof setTimeout> | undefined;
  private pendingRefresh: Promise<void> | undefined;
  private generation = 0;
  private readonly baseUrl: string;
  private readonly onChange: (user: AuthUser | null) => void;
  private readonly fetcher: Fetch;

  constructor(baseUrl: string, onChange: (user: AuthUser | null) => void, fetcher: Fetch = globalThis.fetch.bind(globalThis)) {
    const url = new URL(baseUrl);
    const local = ["localhost", "127.0.0.1", "[::1]"].includes(url.hostname);
    if ((url.protocol !== "https:" && !(local && url.protocol === "http:"))
      || url.username || url.password || url.search || url.hash || url.pathname !== "/") {
      throw new Error("登录服务地址须为 HTTPS 根地址，本机开发可使用 HTTP。");
    }
    this.baseUrl = url.origin;
    this.onChange = onChange;
    this.fetcher = fetcher;
  }

  private async request(path: string, init: RequestInit): Promise<Response> {
    let response: Response;
    try {
      response = await this.fetcher(this.baseUrl + path, {
        ...init, credentials: "omit", cache: "no-store", redirect: "error",
        signal: AbortSignal.timeout(20000),
      });
    } catch {
      throw new AuthError("无法连接服务，请确认服务已启动后重试。", 0);
    }
    if (!response.ok) {
      let message = response.status === 401 ? "登录已失效，请重新登录。" : "服务暂时不可用，请稍后重试。";
      try {
        const body = await response.json();
        if (typeof body.message === "string") message = body.message;
      } catch { /* Keep the safe fallback for non-JSON proxy errors. */ }
      throw new AuthError(message, response.status);
    }
    return response;
  }

  private setSession(session: Session | null) {
    clearTimeout(this.timer);
    this.session = session;
    this.onChange(session?.user ?? null);
    if (session) {
      this.timer = setTimeout(() => {
        void this.refresh().catch(() => { /* refresh clears an expired session */ });
      }, Math.max(1000, (session.expires_in - Math.min(60, session.expires_in / 2)) * 1000));
    }
  }

  async login(email: string, password: string): Promise<void> {
    const generation = ++this.generation;
    this.pendingRefresh = undefined;
    const response = await this.request("/api/auth/login", {
      method: "POST", headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ email: email.trim(), password }),
    });
    const session = parseSession(await response.json());
    if (generation === this.generation) this.setSession(session);
  }

  refresh(): Promise<void> {
    if (this.pendingRefresh) return this.pendingRefresh;
    if (!this.session) return Promise.reject(new AuthError("请先登录。", 401));
    const generation = this.generation;
    const refreshToken = this.session.refresh_token;
    const pending = (async () => {
      try {
        const response = await this.request("/api/auth/refresh", {
          method: "POST", headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ refresh_token: refreshToken }),
        });
        const session = parseSession(await response.json());
        if (generation === this.generation) this.setSession(session);
      } catch (error) {
        if (generation === this.generation) this.setSession(null);
        throw error;
      }
    })();
    this.pendingRefresh = pending;
    void pending.finally(() => {
      if (this.pendingRefresh === pending) this.pendingRefresh = undefined;
    }).catch(() => {});
    return pending;
  }

  async authenticatedRequest(path: string, init: RequestInit = {}): Promise<unknown> {
    if (!this.session) throw new AuthError("请先登录。", 401);
    const generation = this.generation;
    let token = "";
    const send = () => {
      if (generation !== this.generation || !this.session) throw new AuthError("会话已变更，请重新登录。", 401);
      token = this.session.access_token;
      const headers = new Headers(init.headers);
      headers.set("Authorization", `Bearer ${token}`);
      return this.request(path, { ...init, headers });
    };
    try {
      let response: Response;
      try { response = await send(); }
      catch (error) {
        if (!(error instanceof AuthError) || error.status !== 401) throw error;
        if (generation !== this.generation) throw new AuthError("会话已变更，请重新登录。", 401);
        // A concurrent request may already have refreshed this token.
        if (token === this.session?.access_token) await this.refresh();
        response = await send();
      }
      const data = response.status === 204 ? undefined : await response.json().catch(() => {
        throw new AuthError("服务返回了无效数据，请稍后重试。", 502);
      });
      if (generation !== this.generation || !this.session) throw new AuthError("会话已变更，请重新登录。", 401);
      return data;
    } catch (error) {
      if (generation === this.generation && error instanceof AuthError && error.status === 401) this.setSession(null);
      throw error;
    }
  }

  async getUser(): Promise<AuthUser> {
    return await this.authenticatedRequest("/api/auth/me") as AuthUser;
  }

  /** Expose only the server origin, account ID and access token to desktop history. */
  historyCredentials() {
    if (!this.session) throw new AuthError("请先登录。", 401);
    return { apiUrl: this.baseUrl, accessToken: this.session.access_token, userId: this.session.user.id };
  }

  async logout(): Promise<void> {
    const token = this.session?.access_token;
    ++this.generation;
    this.pendingRefresh = undefined;
    this.setSession(null);
    if (!token) return;
    await this.request("/api/auth/logout", { method: "POST", headers: { Authorization: `Bearer ${token}` } });
  }

  dispose() {
    ++this.generation;
    clearTimeout(this.timer);
    this.session = null;
  }
}
