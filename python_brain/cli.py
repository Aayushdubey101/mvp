# cli.py — Phase 4: added embed, parallel agent, diff, graph export commands
import click
import httpx
import sys
import json as json_lib

BRAIN_URL = "http://127.0.0.1:8000"
CORE_URL  = "http://127.0.0.1:8080"

def _post(url, data):
    try:
        r = httpx.post(url, json=data, timeout=120.0)
        r.raise_for_status()
        return r.json()
    except httpx.ConnectError:
        click.echo(f"❌ Cannot connect to {url}", err=True); sys.exit(1)
    except httpx.HTTPStatusError as e:
        click.echo(f"❌ HTTP {e.response.status_code}: {e.response.text}", err=True); sys.exit(1)

def _get(url, as_text=False):
    try:
        r = httpx.get(url, timeout=60.0)
        r.raise_for_status()
        return r.text if as_text else r.json()
    except httpx.ConnectError:
        click.echo(f"❌ Cannot connect to {url}", err=True); sys.exit(1)

brain_post = lambda p, d: _post(f"{BRAIN_URL}{p}", d)
brain_get  = lambda p, **kw: _get(f"{BRAIN_URL}{p}", **kw)
core_post  = lambda p, d: _post(f"{CORE_URL}{p}", d)
core_get   = lambda p, **kw: _get(f"{CORE_URL}{p}", **kw)

# ─────────────────────────────────────────────────────────────────

@click.group()
def cli():
    """MVP — Multi-Agent Project Intelligence SDK v0.4.0"""
    pass

# ── scan ─────────────────────────────────────────────────────────

@cli.command()
@click.argument("project_path")
@click.option("--no-embed", is_flag=True, default=False, help="Skip embedding indexing after scan")
def scan(project_path: str, no_embed: bool):
    """Scan a project, build the brain, and index embeddings."""
    click.echo(f"🔍 Scanning: {project_path}")
    r = brain_post("/project/scan", {"project_root": project_path, "auto_embed": not no_embed})
    click.echo(f"✅ Done:")
    click.echo(f"   Project ID      : {r.get('project_id','?')}")
    click.echo(f"   Files scanned   : {r.get('scanned', 0)}")
    click.echo(f"   Files skipped   : {r.get('skipped', 0)}")
    click.echo(f"   Chunks stored   : {r.get('chunks_generated', 0)}")
    if "embeddings_indexed" in r:
        click.echo(f"   Embeddings      : {r['embeddings_indexed']}")

# ── task ─────────────────────────────────────────────────────────

@cli.command()
@click.argument("description")
@click.option("--agent", "-a", default="coder",
              type=click.Choice(["coder","debugger","refactor","security","parallel"]),
              help="Agent to use. 'parallel' runs coder+security simultaneously.")
@click.option("--session", "-s", default=None, help="Resume a session ID")
@click.option("--old-file", default=None, help="Path to old file for diff-aware Guardian")
def task(description: str, agent: str, session: str, old_file: str):
    """Run a task through the LangGraph pipeline with Guardian validation."""
    click.echo(f"🤖 Agent: {agent}  Task: {description[:80]}")

    payload: dict = {"task": description, "agent_type": agent}
    if session:
        payload["session_id"] = session

    # Phase 4: diff-aware Guardian
    if old_file:
        try:
            with open(old_file, "r", encoding="utf-8") as f:
                payload["old_content"] = f.read()
            payload["file_path"] = old_file
            click.echo(f"   Diff-aware mode: comparing against {old_file}")
        except Exception as e:
            click.echo(f"   ⚠️  Could not read old file: {e}")

    r = brain_post("/task", payload)

    retries = r.get("retries_used", 0)
    click.echo(f"\n{'='*60}")
    click.echo(f"Session ID    : {r.get('session_id','?')}")
    click.echo(f"Validated     : {'✅' if r.get('validated') else '❌'}")
    click.echo(f"Self-heals    : {retries}/2")

    par = r.get("parallel_results")
    if par:
        click.echo(f"Parallel mode : coder={len(par.get('coder',''))} chars  security={len(par.get('security',''))} chars")

    if r.get("warnings"):
        for w in r["warnings"]: click.echo(f"  ⚠️  {w}")

    click.echo(f"\nGuardian: {r.get('guardian_notes','')}")
    click.echo(f"{'='*60}\n{r.get('result','')}")

# ── stats ─────────────────────────────────────────────────────────

@cli.command()
def stats():
    """Show Project Brain stats (active project)."""
    r = core_get("/stats")
    click.echo("📊 Project Brain:")
    for k, v in r.items():
        click.echo(f"   {k:<30}: {v}")

# ── embed ─────────────────────────────────────────────────────────

@cli.command()
@click.argument("project_id")
def embed(project_id: str):
    """Index embeddings for a project (run after scan if auto-embed was skipped)."""
    click.echo(f"🔢 Indexing embeddings for project {project_id[:8]}...")
    r = brain_post("/project/embed", {"project_id": project_id})
    click.echo(f"✅ Indexed {r.get('embeddings_indexed', 0)} chunk embeddings")

# ── graph ─────────────────────────────────────────────────────────

@cli.group()
def graph():
    """Dependency graph operations."""
    pass

@graph.command("build")
def graph_build():
    """Build call graph using AST analysis."""
    click.echo("📊 Building call graph (AST)...")
    r = core_post("/graph/build", {})
    click.echo(f"✅ Nodes: {r.get('nodes',0)}  New edges: {r.get('new_edges_detected',0)}")

@graph.command("show")
def graph_show():
    """Print the dependency graph summary."""
    r = core_get("/graph/all")
    click.echo(f"📊 Graph: {r.get('node_count',0)} nodes  {r.get('edge_count',0)} edges")
    edges = r.get("edges", [])
    if edges:
        click.echo(f"\n{'FROM':<25} → {'TO':<25} TYPE")
        click.echo("─" * 60)
        for e in edges[:40]:
            click.echo(f"{e.get('from_chunk_name',''):<25} → {e.get('to_chunk_name',''):<25} {e.get('edge_type','')}")
        if len(edges) > 40:
            click.echo(f"  ... and {len(edges)-40} more")

@graph.command("export")
@click.option("--format", "-f", "fmt", default="dot",
              type=click.Choice(["dot","json"]), help="Export format")
@click.option("--output", "-o", default=None, help="Output file path")
def graph_export(fmt: str, output: str):
    """Export the dependency graph as DOT or JSON."""
    if fmt == "dot":
        data = brain_get("/graph/export/dot", as_text=True)
        out_path = output or "mvp_graph.dot"
        with open(out_path, "w") as f:
            f.write(data)
        click.echo(f"✅ Graph exported to {out_path}")
        click.echo(f"   Render with: dot -Tsvg {out_path} -o graph.svg")
    else:
        data = brain_get("/graph/export/json")
        out_path = output or "mvp_graph.json"
        with open(out_path, "w") as f:
            json_lib.dump(data, f, indent=2)
        click.echo(f"✅ Graph exported to {out_path}")
        click.echo(f"   Nodes: {len(data.get('nodes',[]))}  Edges: {len(data.get('edges',[]))}")

# ── diff ─────────────────────────────────────────────────────────

@cli.command()
@click.argument("old_file")
@click.argument("new_file")
def diff(old_file: str, new_file: str):
    """Compute a structured diff between two files."""
    try:
        with open(old_file, "r") as f: old = f.read()
        with open(new_file, "r") as f: new = f.read()
    except Exception as e:
        click.echo(f"❌ {e}"); sys.exit(1)

    r = core_post("/diff/compute", {"file_path": old_file, "old_content": old, "new_content": new})
    click.echo(f"📝 Diff: +{r.get('total_added',0)} / -{r.get('total_removed',0)} lines")
    for i, hunk in enumerate(r.get("hunks", [])):
        click.echo(f"\n@@ Hunk {i+1} lines {hunk['new_start']}-{hunk['new_end']} @@")
        for line in hunk.get("removed_lines", []):
            click.echo(click.style(f"- {line.rstrip()}", fg="red"))
        for line in hunk.get("added_lines", []):
            click.echo(click.style(f"+ {line.rstrip()}", fg="green"))

# ── error ─────────────────────────────────────────────────────────

@cli.group()
def error():
    """Runtime error linking."""
    pass

@error.command("submit")
@click.argument("error_text")
def error_submit(error_text: str):
    """Link a runtime error to the responsible chunk."""
    r = core_post("/error/submit", {"raw_error": error_text})
    click.echo(f"🔗 Linked:")
    click.echo(f"   Type    : {r.get('error_type','?')}")
    click.echo(f"   Chunk   : {r.get('matched_chunk_name','not found')}")
    click.echo(f"   File    : {r.get('matched_file','?')}")
    click.echo(f"   Line    : {r.get('matched_line','?')}")

@error.command("recent")
def error_recent():
    """Show last 20 linked runtime errors."""
    rows = core_get("/error/recent")
    if not rows: click.echo("No errors logged."); return
    click.echo(f"🐛 Recent errors ({len(rows)}):")
    click.echo("─" * 70)
    for e in rows:
        click.echo(f"[{e.get('error_type','?'):<20}] chunk={e.get('matched_chunk_name','unlinked'):<25} {e.get('matched_file','?')}")

# ── project ───────────────────────────────────────────────────────

@cli.group()
def project():
    """Multi-project management."""
    pass

@project.command("list")
def project_list():
    """List all registered projects."""
    rows = core_get("/projects")
    if not rows: click.echo("No projects yet. Run: mvp scan <path>"); return
    click.echo(f"📁 Projects ({len(rows)}):")
    click.echo("─" * 80)
    for p in rows:
        scanned = (p.get("last_scanned") or "never")[:10]
        click.echo(
            f"  {p['project_id'][:8]}  {p['name']:<20} "
            f"files={p.get('file_count',0):<5} chunks={p.get('chunk_count',0):<6} "
            f"scanned={scanned}"
        )
        click.echo(f"    path: {p['root_path']}")

@project.command("switch")
@click.argument("project_id")
def project_switch(project_id: str):
    """Switch active project by ID."""
    r = core_post("/projects/switch", {"project_id": project_id})
    click.echo(f"✅ Active project: {r.get('active_project_id')}")

if __name__ == "__main__":
    cli()
