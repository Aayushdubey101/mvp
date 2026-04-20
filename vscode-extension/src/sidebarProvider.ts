// src/sidebarProvider.ts — Activity bar sidebar showing brain stats + project list

import * as vscode from 'vscode';
import { MvpClient } from './mvpClient';

export class SidebarProvider implements vscode.WebviewViewProvider {
    private _view?: vscode.WebviewView;

    constructor(
        private readonly _extensionUri: vscode.Uri,
        private readonly client: MvpClient
    ) {}

    resolveWebviewView(webviewView: vscode.WebviewView) {
        this._view = webviewView;
        webviewView.webview.options = { enableScripts: true };
        webviewView.webview.html = this._getHtml();

        webviewView.webview.onDidReceiveMessage(async msg => {
            switch (msg.type) {
                case 'refresh':    await this._refresh(); break;
                case 'scan':       await vscode.commands.executeCommand('mvp.scanProject'); break;
                case 'openTask':   await vscode.commands.executeCommand('mvp.runTask'); break;
                case 'openGraph':  await vscode.commands.executeCommand('mvp.openDashboard'); break;
                case 'switchProject':
                    await this.client.switchProject(msg.projectId);
                    await this._refresh();
                    break;
            }
        });

        // Initial load
        this._refresh();
        // Auto-refresh every 20s
        const timer = setInterval(() => this._refresh(), 20_000);
        webviewView.onDidDispose(() => clearInterval(timer));
    }

    private async _refresh() {
        if (!this._view) return;
        try {
            const [stats, projects] = await Promise.all([
                this.client.getStats(),
                this.client.listProjects(),
            ]);
            this._view.webview.postMessage({ type: 'data', stats, projects });
        } catch {
            this._view.webview.postMessage({ type: 'offline' });
        }
    }

    private _getHtml(): string {
        return `<!DOCTYPE html>
<html>
<head>
<meta charset="UTF-8">
<style>
  body { font-family: var(--vscode-font-family); font-size: 12px; color: var(--vscode-foreground); margin: 0; padding: 8px; background: var(--vscode-sideBar-background); }
  .section-title { font-size: 10px; text-transform: uppercase; letter-spacing: 1px; color: var(--vscode-descriptionForeground); margin: 12px 0 4px; }
  .stat-row { display: flex; justify-content: space-between; padding: 3px 0; border-bottom: 1px solid var(--vscode-panel-border); }
  .stat-val { font-weight: 600; color: var(--vscode-charts-green); }
  .proj { padding: 6px 8px; border-radius: 3px; cursor: pointer; margin-bottom: 3px; background: var(--vscode-list-inactiveSelectionBackground); }
  .proj:hover { background: var(--vscode-list-hoverBackground); }
  .proj-name { font-weight: 500; }
  .proj-meta { font-size: 10px; color: var(--vscode-descriptionForeground); }
  .btn-row { display: flex; gap: 6px; margin-top: 10px; flex-wrap: wrap; }
  button { background: var(--vscode-button-background); color: var(--vscode-button-foreground); border: none; padding: 5px 10px; border-radius: 3px; cursor: pointer; font-size: 11px; flex: 1; }
  button:hover { background: var(--vscode-button-hoverBackground); }
  .offline { color: var(--vscode-errorForeground); padding: 8px; }
</style>
</head>
<body>
<div id="content"><div class="offline">Connecting to MVP Brain...</div></div>
<div class="btn-row">
  <button onclick="send('scan')">⚡ Scan</button>
  <button onclick="send('openTask')">▶ Task</button>
  <button onclick="send('openGraph')">📊 Graph</button>
  <button onclick="send('refresh')">↻</button>
</div>

<script>
const vscode = acquireVsCodeApi();
function send(type, extra={}) { vscode.postMessage({type, ...extra}); }

window.addEventListener('message', e => {
  const msg = e.data;
  if (msg.type === 'offline') {
    document.getElementById('content').innerHTML = '<div class="offline">⚠️ MVP Brain offline</div>';
    return;
  }
  if (msg.type === 'data') {
    const s = msg.stats;
    const statRows = Object.entries(s).map(([k,v]) =>
      '<div class="stat-row"><span>' + k.replace(/_/g,' ') + '</span><span class="stat-val">' + v + '</span></div>'
    ).join('');

    const projRows = (msg.projects||[]).map(p =>
      '<div class="proj" onclick="send(\'switchProject\',{projectId:\'' + p.project_id + '\'})">' +
      '<div class="proj-name">' + esc(p.name) + '</div>' +
      '<div class="proj-meta">' + p.chunk_count + ' chunks · ' + p.file_count + ' files</div></div>'
    ).join('') || '<div style="color:#666;font-size:11px">No projects yet</div>';

    document.getElementById('content').innerHTML =
      '<div class="section-title">Brain Stats</div>' + statRows +
      '<div class="section-title">Projects</div>' + projRows;
  }
});

function esc(s) { return String(s).replace(/&/g,'&amp;').replace(/</g,'&lt;').replace(/>/g,'&gt;'); }
</script>
</body>
</html>`;
    }
}
