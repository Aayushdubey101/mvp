// src/chunkDecorator.ts — Inline editor decorations
// Adds gutter icons and hover messages showing chunk name + call edges

import * as vscode from 'vscode';
import { MvpClient } from './mvpClient';

export class ChunkDecorator implements vscode.Disposable {
    private _decorationType: vscode.TextEditorDecorationType;
    private _callsType: vscode.TextEditorDecorationType;
    private _disposables: vscode.Disposable[] = [];

    constructor(private client: MvpClient) {
        // Green left-border for chunk definitions
        this._decorationType = vscode.window.createTextEditorDecorationType({
            borderWidth: '0 0 0 2px',
            borderStyle: 'solid',
            borderColor: new vscode.ThemeColor('mvp.chunkBorder'),
            overviewRulerColor: '#00e5a055',
            overviewRulerLane: vscode.OverviewRulerLane.Left,
        });

        // Subtle background for lines that call other indexed chunks
        this._callsType = vscode.window.createTextEditorDecorationType({
            backgroundColor: new vscode.ThemeColor('mvp.callHighlight'),
            isWholeLine: false,
        });
    }

    async decorateFile(filePath: string) {
        const editor = vscode.window.visibleTextEditors.find(
            e => e.document.uri.fsPath === filePath
        );
        if (!editor) return;

        // Normalize path to forward-slash relative
        const ws = vscode.workspace.workspaceFolders?.[0]?.uri.fsPath || '';
        const relPath = filePath.replace(ws, '').replace(/\\/g, '/').replace(/^\//, '');

        let chunks: Array<{
            id: string; name: string; start_line: number; end_line: number; chunk_type: string;
        }> = [];

        try {
            chunks = await this.client.getChunksForFile(relPath);
        } catch {
            // Brain not running or file not indexed — silently skip
            return;
        }

        if (!chunks.length) return;

        const chunkDecorations: vscode.DecorationOptions[] = [];

        for (const chunk of chunks) {
            const startLine = Math.max(0, chunk.start_line - 1);
            const endLine   = Math.max(0, chunk.end_line - 1);

            // Try to get edges for this chunk
            let edgeText = '';
            try {
                const edgeData = await this.client.getChunkEdges(chunk.id);
                const edges = edgeData.edges as Array<{
                    from_chunk_name: string; to_chunk_name: string; edge_type: string;
                }>;
                if (edges.length) {
                    edgeText = '\n\n**Edges:**\n' + edges.slice(0, 8).map(e => {
                        const isOut = e.from_chunk_name === chunk.name;
                        return `  ${isOut ? '→' : '←'} \`${isOut ? e.to_chunk_name : e.from_chunk_name}\` (${e.edge_type})`;
                    }).join('\n');
                }
            } catch { /* skip */ }

            const md = new vscode.MarkdownString(
                `**${chunk.name}** \`${chunk.chunk_type}\`${edgeText}`
            );
            md.isTrusted = true;

            chunkDecorations.push({
                range: new vscode.Range(startLine, 0, endLine, 0),
                hoverMessage: md,
            });
        }

        editor.setDecorations(this._decorationType, chunkDecorations);
    }

    dispose() {
        this._decorationType.dispose();
        this._callsType.dispose();
        this._disposables.forEach(d => d.dispose());
    }
}
