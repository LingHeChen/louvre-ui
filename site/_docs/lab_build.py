"""Package the optional, lazy-loaded in-browser Luau preview."""
import gzip
import re
import shutil

from catalog import HERE, ROOT

LAB = HERE / "lab"
VENDOR = ROOT / "crates/cli/web/vendor"


def runtime():
    core = ROOT / "crates/core"
    vm = (core / "src/vm.rs").read_text(encoding="utf-8")
    modules = re.findall(r'include_str!\("\.\./luau/runtime/(\w+)\.luau"\)', vm)
    if not modules or set(modules) != {p.stem for p in (core / "luau/runtime").glob("*.luau")}:
        raise ValueError("Check the Luau module load order in crates/core/src/vm.rs")
    chunks = []
    for name in modules:
        source = (core / "luau/runtime" / (name + ".luau")).read_text(encoding="utf-8")
        chunks.append(f'modules["./runtime/{name}"] = (function()\n{source}\nend)()')
        if name == "snapshot":
            chunks.append('modules["./snapshot"] = modules["./runtime/snapshot"]')
    source = (core / "luau/ui.luau").read_text(encoding="utf-8")
    chunks.append("local function makeUI(...)\n" + source + "\nend")
    adapter = (LAB / "host.luau").read_text(encoding="utf-8")
    return adapter.replace("-- @louvre-core@", "\n".join(chunks))


def cache_imports(out, cache):
    """Keep static imports, Worker and runtime on the same revision across a Pages deploy."""
    for module in out.glob("*.js"):
        text = module.read_text(encoding="utf-8")
        text = re.sub(r"(?m)^(import .+? from '\./[\w./-]+\.js)';", rf"\1?v={cache}';", text)
        module.write_text(text, encoding="utf-8")


def generate(out):
    out.mkdir(exist_ok=True, parents=True)
    for src in sorted(list(LAB.glob("*.js")) + list(LAB.glob("*.css"))):
        shutil.copyfile(src, out / src.name)
    (out / "runtime.txt").write_text(runtime(), encoding="utf-8")
    # The playground accepts untrusted edits, so keep the restricted host,
    # its bounds and watchdog, but load the exact WASM runtime shipped by the CLI.
    engine = out / "engine"
    engine.mkdir(exist_ok=True)
    code = gzip.decompress((VENDOR / "luau-web.js.gz").read_bytes())
    (engine / "index.js").write_bytes(code + b"\nexport { LuauState };\n")
    licenses = (VENDOR / "LICENSE.txt").read_text(encoding="utf-8")
    licenses += "\n\nLouvre UI · https://github.com/LingHeChen/louvre-ui\n\n"
    licenses += (ROOT / "LICENSE").read_text(encoding="utf-8")
    (out / "licenses.txt").write_text(licenses, encoding="utf-8")
