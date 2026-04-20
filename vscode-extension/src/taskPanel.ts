// src/taskPanel.ts — Webview panel for running tasks inside VSCode
// Shows agent selector, task input, streaming output, Guardian verdict

import * as vscode from 'vscode';
import { MvpClient } from './mvpClient';

export class TaskPanel {
    public static currentPanel: TaskPanel | undefined;
    private readonly _panel: vscode.WebviewPanel;
    private _disposables: vscode.Disposable[] = [];

    static createOrShow(
        extensionUri: vscode.Uri,
        client: MvpClient,
        prefill = '',
        defaultAgent = 'coder'
    ) {
        const column = vscode.window.activeTextEditor
            ? vscode.ViewColumn.Beside : vscode.ViewColumn.One;

        if (TaskPanel.currentPanel) {
            TaskPanel.currentPanel._panel.reveal(column);
            TaskPanel.currentPanel._sendPrefill(prefill, defaultAgent);
            return;
        }

        const panel = vscode.window.createWebviewPanel(
            'mvpTask', 'MVP Task Runner',
            column,
            { enableScripts: true, retainContextWhenHidden: true }
        );

        TaskPanel.currentPanel = new TaskPanel(panel, client);
        TaskPanel.currentPanel._sendPrefill(prefill, defaultAgent);
    }

    private constructor(panel: vscode.WebviewPanel, private client: MvpClient) {
        this._panel = panel;
        this._panel.webview.html = this._getHtml();

        this._panel.webview.onDidReceiveMessage(async msg => {
            if (msg.type === 'run') {
                await this._runTask(msg.task, msg.agent);
            }
        }, null, this._disposables);

        this._panel.onDidDispose(() => this.dispose(), null, this._disposables);
    }

    private _sendPrefill(prefill: string, agent: string) {
        this._panel.webview.postMessage({ type: 'prefill', prefill, agent });
    }

    private async _runTask(task: string, agent: string) {
        this._panel.webview.postMessage({ type: 'status', text: 'Running...' });
        try {
            const result = await this.client.runTask(task, agent);
            this._panel.webview.postMessage({ type: 'result', result });
        } catch (e: any) {
            this._panel.webview.postMessage({ type: 'error', text: e.message });
        }
    }

    dispose() {
        TaskPanel.currentPanel = undefined;
        this._panel.dispose();
        this._disposables.forEach(d => d.dispose());
    }

    private _getHtml(): string {
        return `<!DOCTYPE html>
<html>
<head>
<meta charset="UTF-8">
<style>
  body { font-family: var(--vscode-font-family); background: var(--vscode-editor-background); color: var(--vscode-editor-foreground); padding: 16px; margin: 0; }
  textarea { width: 100%; box-sizing: border-box; background: var(--vscode-input-background); color: var(--vscode-input-foreground); border: 1px solid var(--vscode-input-border); padding: 8px; font-family: var(--vscode-editor-font-family); font-size: 13px; resize: vertical; min-height: 100px; border-radius: 3px; }
  select, button { font-family: var(--vscode-font-family); font-size: 13px; padding: 6px 12px; border-radius: 3px; border: 1px solid var(--vscode-button-border,transparent); cursor: pointer; }
  select { background: var(--vscode-dropdown-background); color: var(--vscode-dropdown-foreground); }
  button { background: var(--vscode-button-background); color: var(--vscode-button-foreground); }
  button:hover { background: var(--vscode-button-hoverBackground); }
  .row { display: flex; gap: 8px; margin-top: 8px; align-items: center; }
  .status { font-size: 11px; color: var(--vscode-descriptionForeground); margin: 8px 0; }
  .result { margin-top: 12px; }
  .verdict { padding: 8px 12px; border-radius: 3px; margin-bottom: 8px; font-size: 12px; }
  .verdict.ok { background: rgba(0,229,160,0.1); border-left: 3px solid #00e5a0; }
  .verdict.fail { background: rgba(255,107,53,0.1); border-left: 3px solid #ff6b35; }
  pre { background: var(--vscode-textCodeBlock-background); padding: 12px; border-radius: 3px; overflow-x: auto; font-size: 12px; white-space: pre-wrap; word-break: break-word; max-height: 400px; overflow-y: auto; }
  .warn { color: var(--vscode-editorWarning-foreground); font-size: 11px; }
  h3 { font-size: 14px; margin: 0 0 12px; }
  .spinner { display: inline-block; width: 12px; height: 12px; border: 2px solid #555; border-top-color: #00e5a0; border-radius: 50%; animation: spin .7s linear infinite; margin-right: 6px; }
  @keyframes spin { to { transform: rotate(360deg); } }
</style>
</head>
<body>
<h3>⚡ MVP Task Runner</h3>
<textarea id="task" placeholder="Describe the task..."></textarea>
<div class="row">
  <select id="agent">
    <option value="coder">coder</option>
    <option value="debugger">debugger</option>
    <option value="refactor">refactor</option>
    <option value="security">security</option>
    <option value="tester">tester</option>
    <option value="parallel">parallel (coder+security)</option>
  </select>
  <button onclick="run()">▶ Run</button>
</div>
<div class="status" id="status"></div>
<div class="result" id="result"></div>

<script>
const vscode = acquireVsCodeApi();

window.addEventListener('message', e => {
  const msg = e.data;
  if (msg.type === 'prefill') {
    document.getElementById('task').value = msg.prefill;
    document.getElementById('agent').value = msg.agent;
  }
  if (msg.type === 'status') {
    document.getElementById('status').innerHTML = '<span class="spinner"></span>' + msg.text;
    document.getElementById('result').innerHTML = '';
  }
  if (msg.type === 'result') {
    const r = msg.result;
    const valid = r.validated;
    const retries = r.retries_used || 0;
    const warnings = (r.warnings || []).map(w => '<div class="warn">⚠️ ' + esc(w) + '</div>').join('');
    const par = r.parallel_results ? '<div class="warn" style="margin-top:4px">Parallel: coder + security ran simultaneously</div>' : '';
    document.getElementById('status').innerHTML = '';
    document.getElementById('result').innerHTML = \`
      <div class="verdict \${valid ? 'ok' : 'fail'}">
        <strong>\${valid ? '✓ Validated' : '✗ Not validated'}</strong> · retries: \${retries}/2 · session: \${(r.session_id||'').slice(0,8)}
        \${warnings}\${par}
        <div style="margin-top:4px;font-size:11px;opacity:.8">\${esc(r.guardian_notes||'')}</div>
      </div>
      <pre>\${esc(r.result||'')}</pre>\`;
  }
  if (msg.type === 'error') {
    document.getElementById('status').innerHTML = '';
    document.getElementById('result').innerHTML = '<div class="verdict fail">❌ ' + esc(msg.text) + '</div>';
  }
});

function run() {
  const task = document.getElementById('task').value.trim();
  const agent = document.getElementById('agent').value;
  if (!task) return;
  vscode.postMessage({ type: 'run', task, agent });
}

function esc(s) {
  return String(s).replace(/&/g,'&amp;').replace(/</g,'&lt;').replace(/>/g,'&gt;');
}

document.getElementById('task').addEventListener('keydown', e => {
  if ((e.ctrlKey || e.metaKey) && e.key === 'Enter') run();
});
</script>
</body>
</html>`;
    }
}
