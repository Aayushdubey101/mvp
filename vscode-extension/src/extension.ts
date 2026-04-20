// src/extension.ts — MVP VSCode Extension entry point
// Registers all commands, activates sidebar, status bar, and decorators

import * as vscode from 'vscode';
import { MvpClient } from './mvpClient';
import { TaskPanel } from './taskPanel';
import { GraphPanel } from './graphPanel';
import { ChunkDecorator } from './chunkDecorator';
import { StatusBarManager } from './statusBar';
import { SidebarProvider } from './sidebarProvider';

let decorator: ChunkDecorator | undefined;
let statusBar: StatusBarManager | undefined;

export function activate(context: vscode.ExtensionContext) {
    const config = vscode.workspace.getConfiguration('mvp');
    const rustUrl: string  = config.get('rustCoreUrl',   'http://127.0.0.1:8080');
    const brainUrl: string = config.get('pythonBrainUrl', 'http://127.0.0.1:8000');

    const client = new MvpClient(rustUrl, brainUrl);

    // Status bar
    statusBar = new StatusBarManager(client);
    statusBar.start();
    context.subscriptions.push(statusBar);

    // Chunk decorator (inline edges in editor)
    decorator = new ChunkDecorator(client);
    context.subscriptions.push(decorator);

    // Sidebar webview
    const sidebarProvider = new SidebarProvider(context.extensionUri, client);
    context.subscriptions.push(
        vscode.window.registerWebviewViewProvider('mvp.sidebarView', sidebarProvider)
    );

    // ── Commands ─────────────────────────────────────────────────

    context.subscriptions.push(
        vscode.commands.registerCommand('mvp.scanProject', async () => {
            const root = vscode.workspace.workspaceFolders?.[0]?.uri.fsPath;
            if (!root) {
                vscode.window.showErrorMessage('MVP: No workspace folder open');
                return;
            }
            await vscode.window.withProgress(
                { location: vscode.ProgressLocation.Notification, title: 'MVP: Scanning project...', cancellable: false },
                async () => {
                    try {
                        const result = await client.scanProject(root);
                        vscode.window.showInformationMessage(
                            `MVP: Scanned ${result.scanned} files, ${result.chunks_generated} chunks indexed`
                        );
                        statusBar?.refresh();
                    } catch (e: any) {
                        vscode.window.showErrorMessage(`MVP Scan failed: ${e.message}`);
                    }
                }
            );
        })
    );

    context.subscriptions.push(
        vscode.commands.registerCommand('mvp.runTask', async () => {
            const editor = vscode.window.activeTextEditor;
            const selection = editor?.document.getText(editor.selection);
            const prefill = selection ? `Regarding this code:\n\n${selection}\n\n` : '';
            TaskPanel.createOrShow(context.extensionUri, client, prefill);
        })
    );

    context.subscriptions.push(
        vscode.commands.registerCommand('mvp.runParallel', async () => {
            const editor = vscode.window.activeTextEditor;
            const selection = editor?.document.getText(editor.selection);
            const prefill = selection ? `Regarding this code:\n\n${selection}\n\n` : '';
            TaskPanel.createOrShow(context.extensionUri, client, prefill, 'parallel');
        })
    );

    context.subscriptions.push(
        vscode.commands.registerCommand('mvp.showChunkEdges', async () => {
            const editor = vscode.window.activeTextEditor;
            if (!editor) return;
            await decorator?.decorateFile(editor.document.uri.fsPath);
        })
    );

    context.subscriptions.push(
        vscode.commands.registerCommand('mvp.showStats', async () => {
            try {
                const stats = await client.getStats();
                const lines = Object.entries(stats)
                    .map(([k, v]) => `${k}: ${v}`)
                    .join('\n');
                vscode.window.showInformationMessage(`MVP Brain Stats:\n${lines}`, { modal: true });
            } catch (e: any) {
                vscode.window.showErrorMessage(`MVP: ${e.message}`);
            }
        })
    );

    context.subscriptions.push(
        vscode.commands.registerCommand('mvp.exportGraph', async () => {
            const uri = await vscode.window.showSaveDialog({
                defaultUri: vscode.Uri.file('mvp_graph.dot'),
                filters: { 'DOT Graph': ['dot'], 'JSON': ['json'] }
            });
            if (!uri) return;
            try {
                const fmt = uri.fsPath.endsWith('.json') ? 'json' : 'dot';
                if (fmt === 'dot') {
                    const dot = await client.exportGraphDot();
                    await vscode.workspace.fs.writeFile(uri, Buffer.from(dot, 'utf8'));
                } else {
                    const json = await client.exportGraphJson();
                    await vscode.workspace.fs.writeFile(uri, Buffer.from(JSON.stringify(json, null, 2), 'utf8'));
                }
                vscode.window.showInformationMessage(`MVP: Graph exported to ${uri.fsPath}`);
            } catch (e: any) {
                vscode.window.showErrorMessage(`MVP Export failed: ${e.message}`);
            }
        })
    );

    context.subscriptions.push(
        vscode.commands.registerCommand('mvp.openDashboard', () => {
            GraphPanel.createOrShow(context.extensionUri, client);
        })
    );

    // Auto-scan on open if configured
    if (config.get<boolean>('autoScanOnOpen', false)) {
        vscode.commands.executeCommand('mvp.scanProject');
    }

    // Re-decorate on file change
    vscode.window.onDidChangeActiveTextEditor(editor => {
        if (editor) decorator?.decorateFile(editor.document.uri.fsPath);
    }, null, context.subscriptions);
}

export function deactivate() {
    decorator?.dispose();
    statusBar?.dispose();
}
