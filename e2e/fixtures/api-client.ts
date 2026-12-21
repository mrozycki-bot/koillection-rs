import { APIRequestContext, APIResponse } from '@playwright/test';

export class ApiClient {
  private token: string | null = null;

  constructor(private readonly request: APIRequestContext) {}

  async authenticate(username: string, password: string): Promise<string> {
    const res = await this.request.post('/api/authentication_token', {
      data: { username, password },
      headers: { 'Content-Type': 'application/json', Accept: 'application/json' },
    });
    if (!res.ok()) {
      throw new Error(`Auth failed (${res.status()}): ${await res.text()}`);
    }
    const body = (await res.json()) as { token: string };
    this.token = body.token;
    return body.token;
  }

  setToken(token: string | null): void {
    this.token = token;
  }

  private headers(extra: Record<string, string> = {}): Record<string, string> {
    const h: Record<string, string> = {
      Accept: 'application/ld+json',
      ...extra,
    };
    if (this.token) {
      h['Authorization'] = `Bearer ${this.token}`;
    }
    return h;
  }

  get(path: string, accept = 'application/ld+json'): Promise<APIResponse> {
    return this.request.get(path, { headers: this.headers({ Accept: accept }) });
  }

  post(path: string, data: unknown, accept = 'application/ld+json'): Promise<APIResponse> {
    return this.request.post(path, {
      data,
      headers: this.headers({ 'Content-Type': 'application/ld+json', Accept: accept }),
    });
  }

  put(path: string, data: unknown, accept = 'application/ld+json'): Promise<APIResponse> {
    return this.request.put(path, {
      data,
      headers: this.headers({ 'Content-Type': 'application/ld+json', Accept: accept }),
    });
  }

  patch(path: string, data: unknown, accept = 'application/ld+json'): Promise<APIResponse> {
    return this.request.patch(path, {
      data,
      headers: this.headers({
        'Content-Type': 'application/merge-patch+json',
        Accept: accept,
      }),
    });
  }

  delete(path: string): Promise<APIResponse> {
    return this.request.delete(path, { headers: this.headers() });
  }

  uploadMultipart(
    path: string,
    fieldName: string,
    filename: string,
    mimeType: string,
    buffer: Buffer
  ): Promise<APIResponse> {
    return this.request.post(path, {
      headers: this.headers(),
      multipart: {
        [fieldName]: {
          name: filename,
          mimeType,
          buffer,
        },
      },
    });
  }
}
