"""Build full Web examples independently of the constrained playground, without npm."""
from pathlib import Path
import subprocess
import tempfile


def export_apps(docs, cli):
    # Pages first builds the pure-Python docs, then supplies the native CLI.
    # The static-only build keeps its source downloads and has no dead links.
    examples = docs / "examples"
    page = docs / "components/table/index.html"
    slot = "<!--web-app:orders-->"
    link = ('<a class="web-app" href="../../examples/orders.html">'
            '<svg class="icon" aria-hidden="true"><use href="../../symbols.svg#play"/></svg>试用订单表格</a>')
    body = page.read_text(encoding="utf-8")
    if body.count(slot) + body.count(link) != 1:
        raise ValueError("Expected a single orders demo slot")
    with tempfile.TemporaryDirectory(dir=examples) as tmp:
        out = Path(tmp) / "orders.html"
        subprocess.run([cli, "build", examples / "orders.luau", "--web", "--single-file", "-o", out],
                       check=True, timeout=60)
        if not out.is_file() or b"louvre" not in out.read_bytes():
            raise ValueError("Missing standalone orders application")
        out.chmod(0o644)
        out.replace(examples / out.name)
        if slot in body:
            updated = Path(tmp) / page.name
            updated.write_text(body.replace(slot, link), encoding="utf-8")
            updated.replace(page)
