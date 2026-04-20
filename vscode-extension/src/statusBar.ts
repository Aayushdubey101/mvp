// src/statusBar.ts — Status bar item showing Brain status + active project

import * as vscode from 'vscode';
import { MvpClient } from './mvpClient';

export class StatusBarManager implements vscode.Disposable {
    private _item: vscode.StatusBarItem;
    private _timer: NodeJS.Timeout | undefined;

    constructor(private client: MvpClient) {
        this._item = vscode.window.createStatusBarItem(
            vscode.StatusBarAlignment.Left, 100
        );
        this._item.command = 'mvp.showStats';
        this._item.tooltip = 'Click to show MVP Brain stats';
        this._item.show();
    }

    start() {
        this.refresh();
        this._timer = setInterval(() => this.refresh(), 15_000);
    }

    async refresh() {
        try {
            await this.client.healthRust();
            // Rust is up — get stats
            try {
                const stats = await this.client.getStats();
                const chunks = stats['chunks_stored'] ?? '?';
                const embs   = stats['embeddings_stored'] ?? '?';
                this._item.text = `$(brain) MVP ✓  chunks:${chunks}  emb:${embs}`;
                this._item.backgroundColor = undefined;
            } catch {
                this._item.text = '$(brain) MVP ✓';
                this._item.backgroundColor = undefined;
            }
        } catch {
            this._item.text = '$(brain) MVP ✗ offline';
            this._item.backgroundColor = new vscode.ThemeColor('statusBarItem.errorBackground');
        }
    }

    dispose() {
        if (this._timer) clearInterval(this._timer);
        this._item.dispose();
    }
}
