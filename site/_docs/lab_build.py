"""Package the optional, lazy-loaded in-browser Luau preview."""
from hashlib import sha256
import re
import shutil
import tarfile
from urllib.request import urlopen

from catalog import HERE, ROOT

ARCHIVE = "luau-web-1.5.1.tgz"
SHA256 = "4be7763e4c96039b3f4638554f65fc1059d3e191b01e2e32932de08bba1b6386"
URL = f"https://registry.npmjs.org/luau-web/-/{ARCHIVE}"
LAB = HERE / "lab"


def dependency():
    archive = ROOT / "target/docs-deps" / ARCHIVE
    if not archive.is_file():
        archive.parent.mkdir(exist_ok=True, parents=True)
        with urlopen(URL, timeout=30) as response:
            data = response.read(1_500_000)
        if sha256(data).hexdigest() != SHA256:
            raise ValueError(f"Unexpected content from {URL}")
        archive.write_bytes(data)
    if sha256(archive.read_bytes()).hexdigest() != SHA256:
        raise ValueError(f"Unexpected digest for {archive}")
    return archive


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


def asyncify_in_worker(source):
    # luau-web 1.5.1 ships a single-file WASM image. Its Asyncify glue uses the same
    # web loader in a window and worker, but the generated assertion excludes all
    # workers. Support only our dedicated worker. Never run a user's VM on the page.
    guard = (b'assert(!ENVIRONMENT_IS_WORKER,"worker environment detected but not enabled at build time '
             b'(add `worker` to `-sENVIRONMENT` to enable)");')
    if source.count(guard) != 1 or b"ENVIRONMENT_IS_WEB||ENVIRONMENT_IS_WORKER" not in source:
        raise ValueError("Re-check Asyncify worker support when upgrading Luau Web")
    dedicated = (b'assert(!ENVIRONMENT_IS_WORKER||(typeof DedicatedWorkerGlobalScope==="function"'
                 b'&&globalThis instanceof DedicatedWorkerGlobalScope),"Expected a dedicated Luau worker");')
    return source.replace(guard, dedicated)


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
    with tarfile.open(dependency()) as files:
        for file in ("index.js", "lib/Luau.Web.Asyncify.js", "lib/Luau.Web.JSPI.js"):
            dest = out / "engine" / file
            dest.parent.mkdir(parents=True, exist_ok=True)
            member = files.getmember("package/src/" + file)
            if not member.isfile() or member.size > 2_000_000:
                raise ValueError(f"Invalid JS bundle: {file}")
            content = files.extractfile(member).read()
            if file.endswith(".Asyncify.js"):
                content = asyncify_in_worker(content)
            dest.write_bytes(content)
        licenses = "Luau Web 1.5.1 · https://github.com/xNasuni/luau-web\n\n"
        licenses += "Louvre UI adapts the Asyncify loader for execution in a dedicated Web Worker.\n\n"
        licenses += files.extractfile("package/LICENSE").read().decode("utf-8")
    licenses += "\n\nLuau · https://github.com/luau-lang/luau\n\n"
    licenses += (LAB / "LUAU-LICENSE.txt").read_text(encoding="utf-8")
    licenses += "\n\nLouvre UI · https://github.com/LingHeChen/louvre-ui\n\n"
    licenses += (ROOT / "LICENSE").read_text(encoding="utf-8")
    (out / "licenses.txt").write_text(licenses, encoding="utf-8")
