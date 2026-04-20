// src/graphPanel.ts — D3 force graph inside VSCode webview

import * as vscode from 'vscode';
import { MvpClient } from './mvpClient';

export class GraphPanel {
    public static currentPanel: GraphPanel | undefined;
    private readonly _panel: vscode.WebviewPanel;
    private _disposables: vscode.Disposable[] = [];

    static createOrShow(extensionUri: vscode.Uri, client: MvpClient) {
        if (GraphPanel.currentPanel) {
            GraphPanel.currentPanel._panel.reveal(vscode.ViewColumn.One);
            GraphPanel.currentPanel._loadGraph();
            return;
        }
        const panel = vscode.window.createWebviewPanel(
            'mvpGraph', 'MVP Dependency Graph',
            vscode.ViewColumn.One,
            { enableScripts: true, retainContextWhenHidden: true }
        );
        GraphPanel.currentPanel = new GraphPanel(panel, client);
    }

    private constructor(panel: vscode.WebviewPanel, private client: MvpClient) {
        this._panel = panel;
        this._panel.webview.html = this._getHtml();

        this._panel.webview.onDidReceiveMessage(async msg => {
            if (msg.type === 'ready') await this._loadGraph();
            if (msg.type === 'buildGraph') {
                await this.client.buildGraph();
                await this._loadGraph();
            }
        }, null, this._disposables);

        this._panel.onDidDispose(() => this.dispose(), null, this._disposables);
    }

    private async _loadGraph() {
        try {
            const data = await this.client.getGraph();
            this._panel.webview.postMessage({ type: 'graph', data });
        } catch (e: any) {
            this._panel.webview.postMessage({ type: 'error', text: e.message });
        }
    }

    dispose() {
        GraphPanel.currentPanel = undefined;
        this._panel.dispose();
        this._disposables.forEach(d => d.dispose());
    }

    private _getHtml(): string {
        return `<!DOCTYPE html>
<html>
<head>
<meta charset="UTF-8">
<script src="https://cdnjs.cloudflare.com/ajax/libs/d3/7.8.5/d3.min.js"></script>
<style>
  body { margin:0; background: var(--vscode-editor-background); color: var(--vscode-editor-foreground); font-family: var(--vscode-font-family); overflow: hidden; }
  #toolbar { padding: 8px 14px; background: var(--vscode-sideBar-background); border-bottom: 1px solid var(--vscode-panel-border); display:flex; gap:10px; align-items:center; font-size:12px; }
  button { background: var(--vscode-button-background); color: var(--vscode-button-foreground); border:none; padding:4px 10px; border-radius:3px; cursor:pointer; font-size:11px; }
  #svg { width:100vw; height: calc(100vh - 40px); }
  .tooltip { position:fixed; background:var(--vscode-editorHoverWidget-background); border:1px solid var(--vscode-editorHoverWidget-border); border-radius:3px; padding:5px 8px; font-size:11px; pointer-events:none; display:none; }
</style>
</head>
<body>
<div id="toolbar">
  <span id="info">Loading graph...</span>
  <button onclick="vscode.postMessage({type:'buildGraph'})">Rebuild (AST)</button>
</div>
<svg id="svg"></svg>
<div class="tooltip" id="tip"></div>
<script>
const vscode = acquireVsCodeApi();
vscode.postMessage({type:'ready'});

window.addEventListener('message', e => {
  if (e.data.type === 'graph') renderGraph(e.data.data);
  if (e.data.type === 'error') document.getElementById('info').textContent = 'Error: ' + e.data.text;
});

function renderGraph(data) {
  const svg = d3.select('#svg');
  svg.selectAll('*').remove();
  const W = window.innerWidth, H = window.innerHeight - 40;

  document.getElementById('info').textContent = data.node_count + ' nodes · ' + data.edge_count + ' edges';

  if (!data.nodes?.length) {
    svg.append('text').attr('x',W/2).attr('y',H/2).attr('text-anchor','middle')
      .attr('fill','#888').attr('font-size',13)
      .text('No graph — scan a project first');
    return;
  }

  svg.append('defs').append('marker').attr('id','arr')
    .attr('viewBox','0 -4 8 8').attr('refX',16).attr('refY',0)
    .attr('markerWidth',5).attr('markerHeight',5).attr('orient','auto')
    .append('path').attr('d','M0,-4L8,0L0,4').attr('fill','#555');

  const g = svg.append('g');
  svg.call(d3.zoom().scaleExtent([0.1,4]).on('zoom', e => g.attr('transform', e.transform)));

  const col = t => ({calls:'#00e5a0',imports:'#4488ff',implements:'#a855f7'}[t]||'#555');
  const nodes = data.nodes.map(n => ({...n}));
  const links = (data.edges||[]).map(e => ({
    source: nodes.find(n => n.chunk_id===e.from_chunk_id||n.id===e.from_chunk_id),
    target: nodes.find(n => n.chunk_id===e.to_chunk_id||n.id===e.to_chunk_id),
    type: e.edge_type,
  })).filter(e => e.source&&e.target);

  const sim = d3.forceSimulation(nodes)
    .force('link', d3.forceLink(links).id(d => d.chunk_id||d.id).distance(70).strength(0.4))
    .force('charge', d3.forceManyBody().strength(-180))
    .force('center', d3.forceCenter(W/2, H/2))
    .force('collide', d3.forceCollide(18));

  const link = g.append('g').selectAll('line').data(links).enter().append('line')
    .attr('stroke', d => col(d.type)).attr('stroke-opacity',.5).attr('stroke-width',1.2)
    .attr('marker-end','url(#arr)');

  const node = g.append('g').selectAll('g').data(nodes).enter().append('g')
    .attr('cursor','pointer')
    .call(d3.drag()
      .on('start',(e,d)=>{if(!e.active)sim.alphaTarget(0.3).restart();d.fx=d.x;d.fy=d.y;})
      .on('drag',(e,d)=>{d.fx=e.x;d.fy=e.y;})
      .on('end',(e,d)=>{if(!e.active)sim.alphaTarget(0);d.fx=null;d.fy=null;})
    )
    .on('mouseover',(e,d)=>{
      const t=document.getElementById('tip');
      t.style.display='block';t.style.left=(e.clientX+10)+'px';t.style.top=(e.clientY-6)+'px';
      t.textContent=(d.name||d.chunk_name||'?')+' · '+(d.file_path||'');
    })
    .on('mouseout',()=>{document.getElementById('tip').style.display='none';});

  node.append('circle').attr('r',7)
    .attr('fill','transparent')
    .attr('stroke', d => {
      const t = (d.chunk_type||d.type||'');
      if (t.includes('Function')) return '#00e5a0';
      if (t.includes('Class')||t.includes('Struct')) return '#4488ff';
      return '#666';
    })
    .attr('stroke-width',1.5);

  node.append('text').attr('dy',18).attr('text-anchor','middle')
    .attr('font-size',9).attr('fill','#888')
    .text(d => { const n=d.name||d.chunk_name||'?'; return n.length>12?n.slice(0,10)+'..':n; });

  sim.on('tick', () => {
    link.attr('x1',d=>d.source.x).attr('y1',d=>d.source.y)
        .attr('x2',d=>d.target.x).attr('y2',d=>d.target.y);
    node.attr('transform', d => 'translate('+d.x+','+d.y+')');
  });
}
</script>
</body>
</html>`;
    }
}
