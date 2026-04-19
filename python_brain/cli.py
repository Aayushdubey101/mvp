# cli.py — Phase 3: added project list/switch commands, retries display
import click
import httpx
import sys

BRAIN_URL = "http://127.0.0.1:8000"
CORE_URL  = "http://127.0.0.1:8080"

def _post(url: str, data: dict) -> dict:
    try:
        r = httpx.post(url, json=data, timeout=120.0)
        r.raise_for_status()
        return r.json()
    except httpx.ConnectError:
        click.echo(f"❌ Cannot connect to {url}", err=True); sys.exit(1)
    except httpx.HTTPStatusError as e:
        click.echo(f"❌ HTTP {e.response.status_code}: {e.response.text}", err=True); sys.exit(1)

def _get(url: str) -> dict:
    try:
        r = httpx.get(url, timeout=30.0)
        r.raise_for_status()
        return r.json()
    except httpx.ConnectError:
        click.echo(f"❌ Cannot connect to {url}", err=True); sys.exit(1)

def brain_post(path, data): return _post(f"{BRAIN_URL}{path}", data)
def brain_get(path):        return _get(f"{BRAIN_URL}{path}")
def core_post(path, data):  return _post(f"{CORE_URL}{path}", data)
def core_get(path):         return _get(f"{CORE_URL}{path}")

@click.group()
def cli():
    """MVP — Multi-Agent Project Intelligence SDK v0.3.0"""
    pass

# ── scan ──────────────────────────────────────────────────────────

@cli.command()
@click.argument("project_path")
def scan(project_path: str):
    """Scan a project — registers it and builds the Project Brain."""
    click.echo(f"🔍 Scanning: {project_path}")
    r = brain_post("/project/scan", {"project_root": project_path})
    click.echo(f"✅ Done:")
    click.echo(f"   Project ID    : {r.get('project_id','?')}")
    click.echo(f"   Files scanned : {r.get('scanned',0)}")
    click.echo(f"   Files skipped : {r.get('skipped',0)}")
    click.echo(f"   Chunks stored : {r.get('chunks_generated',0)}")

# ── task ──────────────────────────────────────────────────────────

@cli.command()
@click.argument("description")
@click.option("--agent", "-a", default="coder",
              type=click.Choice(["coder","debugger","refactor","security"]))
@click.option("--session", "-s", default=None, help="Resume session ID")
def task(description: str, agent: str, session: str):
    """Run a task through the LangGraph pipeline with Guardian validation."""
    click.echo(f"🤖 Agent: {agent}  Task: {description[:80]}")
    payload = {"task": description, "agent_type": agent}
    if session: payload["session_id"] = session
    r = brain_post("/task", payload)

    retries = r.get("retries_used", 0)
    click.echo(f"\n{'='*60}")
    click.echo(f"Session ID    : {r.get('session_id')}")
    click.echo(f"Validated     : {'✅' if r.get('validated') else '❌'}")
    click.echo(f"Self-heals    : {retries} / 2")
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
        click.echo(f"   {k:<28}: {v}")

# ── graph ─────────────────────────────────────────────────────────

@cli.group()
def graph():
    """Dependency graph operations."""
    pass

@graph.command("build")
def graph_build():
    """Build call graph using AST analysis (Phase 3)."""
    click.echo("📊 Building call graph (AST)...")
    r = core_post("/graph/build", {})
    click.echo(f"✅ Nodes: {r.get('nodes',0)}  New edges: {r.get('new_edges_detected',0)}")

@graph.command("show")
def graph_show():
    """Print the dependency graph."""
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
    """Multi-project management (Phase 3)."""
    pass

@project.command("list")
def project_list():
    """List all registered projects."""
    rows = core_get("/projects")
    if not rows: click.echo("No projects registered yet. Run: mvp scan <path>"); return
    click.echo(f"📁 Projects ({len(rows)}):")
    click.echo("─" * 80)
    for p in rows:
        scanned = p.get("last_scanned","never")[:10] if p.get("last_scanned") else "never"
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
