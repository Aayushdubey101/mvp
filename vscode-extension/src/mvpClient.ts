// src/mvpClient.ts — HTTP client for VSCode extension
// Talks to Rust Core (:8080) and Python Brain (:8000)

import * as https from 'https';
import * as http from 'http';

export class MvpClient {
    constructor(
        public readonly rustUrl: string,
        public readonly brainUrl: string
    ) {}

    private async request<T>(base: string, path: string, method = 'GET', body?: unknown): Promise<T> {
        return new Promise((resolve, reject) => {
            const url = new URL(base + path);
            const data = body ? JSON.stringify(body) : undefined;
            const options = {
                hostname: url.hostname,
                port:     Number(url.port) || (url.protocol === 'https:' ? 443 : 80),
                path:     url.pathname + url.search,
                method,
                headers: {
                    'Content-Type': 'application/json',
                    ...(data ? { 'Content-Length': Buffer.byteLength(data) } : {}),
                },
            };
            const lib = url.protocol === 'https:' ? https : http;
            const req = lib.request(options, res => {
                let raw = '';
                res.on('data', chunk => raw += chunk);
                res.on('end', () => {
                    if (res.statusCode && res.statusCode >= 400) {
                        reject(new Error(`HTTP ${res.statusCode}: ${raw}`));
                        return;
                    }
                    try { resolve(JSON.parse(raw)); }
                    catch { resolve(raw as unknown as T); }
                });
            });
            req.on('error', reject);
            if (data) req.write(data);
            req.end();
        });
    }

    private rust<T>(path: string, method?: string, body?: unknown) {
        return this.request<T>(this.rustUrl, path, method, body);
    }

    private brain<T>(path: string, method?: string, body?: unknown) {
        return this.request<T>(this.brainUrl, path, method, body);
    }

    // ── Status ─────────────────────────────────────────────────

    async healthRust(): Promise<{ status: string }> {
        return this.rust('/health');
    }

    async healthBrain(): Promise<{ status: string }> {
        return this.brain('/health');
    }

    // ── Project ────────────────────────────────────────────────

    async scanProject(projectRoot: string): Promise<{
        project_id: string; scanned: number; skipped: number;
        errors: number; chunks_generated: number; embeddings_indexed?: number;
    }> {
        return this.brain('/project/scan', 'POST', { project_root: projectRoot, auto_embed: true });
    }

    async listProjects(): Promise<Array<{
        project_id: string; name: string; root_path: string;
        file_count: number; chunk_count: number;
    }>> {
        return this.rust('/projects');
    }

    async switchProject(projectId: string): Promise<void> {
        await this.rust('/projects/switch', 'POST', { project_id: projectId });
    }

    // ── Stats ──────────────────────────────────────────────────

    async getStats(): Promise<Record<string, number | string | null>> {
        return this.rust('/stats');
    }

    // ── Task ───────────────────────────────────────────────────

    async runTask(task: string, agentType = 'coder', sessionId?: string): Promise<{
        session_id: string; result: string; validated: boolean;
        guardian_notes: string; warnings: string[]; retries_used: number;
        parallel_results?: { coder: string; security: string };
    }> {
        return this.brain('/task', 'POST', { task, agent_type: agentType, session_id: sessionId });
    }

    // ── Chunks ─────────────────────────────────────────────────

    async searchChunks(query: string): Promise<Array<{
        id: string; name: string; file_path: string;
        start_line: number; end_line: number; content: string;
    }>> {
        return this.rust('/chunks/search', 'POST', { query });
    }

    async getChunksForFile(filePath: string): Promise<Array<{
        id: string; name: string; file_path: string;
        start_line: number; end_line: number; chunk_type: string;
    }>> {
        return this.rust('/chunks/file', 'POST', { file_path: filePath });
    }

    // ── Graph ──────────────────────────────────────────────────

    async buildGraph(): Promise<{ nodes: number; new_edges_detected: number }> {
        return this.rust('/graph/build', 'POST', {});
    }

    async getGraph(): Promise<{
        nodes: unknown[]; edges: unknown[];
        node_count: number; edge_count: number;
    }> {
        return this.rust('/graph/all');
    }

    async getChunkEdges(chunkId: string): Promise<{ chunk_id: string; edges: unknown[] }> {
        return this.rust(`/graph/chunk/${chunkId}`);
    }

    async exportGraphDot(): Promise<string> {
        return this.request<string>(this.rustUrl, '/graph/export/dot');
    }

    async exportGraphJson(): Promise<unknown> {
        return this.rust('/graph/export/json');
    }

    // ── Errors ─────────────────────────────────────────────────

    async getRecentErrors(): Promise<Array<{
        id: string; error_type: string;
        matched_chunk_name?: string; matched_file?: string; matched_line?: number;
    }>> {
        return this.rust('/error/recent');
    }

    async submitError(rawError: string): Promise<{
        error_type: string; matched_chunk_name?: string;
        matched_file?: string; matched_line?: number;
    }> {
        return this.rust('/error/submit', 'POST', { raw_error: rawError });
    }

    // ── SSE Streaming (Phase 5) ────────────────────────────────
    // Returns an async generator that yields log lines from /task/stream

    async *streamTask(task: string, agentType = 'coder'): AsyncGenerator<string> {
        const url = new URL(this.brainUrl + '/task/stream');
        const body = JSON.stringify({ task, agent_type: agentType });

        yield* this._sseStream(url, body);
    }

    private async *_sseStream(url: URL, body: string): AsyncGenerator<string> {
        // Node http streaming — collect chunks as they arrive
        yield await new Promise<string>((resolve) => resolve(''));
        // Simplified: collect whole response, yield lines
        // Full SSE parsing would use EventSource but Node http is simpler in extension context
        const full = await new Promise<string>((resolve, reject) => {
            const lib = url.protocol === 'https:' ? https : http;
            const options = {
                hostname: url.hostname,
                port: Number(url.port) || 80,
                path: url.pathname,
                method: 'POST',
                headers: { 'Content-Type': 'application/json', 'Accept': 'text/event-stream' },
            };
            let data = '';
            const req = lib.request(options, res => {
                res.on('data', chunk => data += chunk.toString());
                res.on('end', () => resolve(data));
            });
            req.on('error', reject);
            req.write(body);
            req.end();
        });
        for (const line of full.split('\n')) {
            if (line.startsWith('data: ')) {
                yield line.slice(6);
            }
        }
    }
}
