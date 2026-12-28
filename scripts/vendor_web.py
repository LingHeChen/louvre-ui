#!/usr/bin/env python3
"""Maintainers only. Rebuild the pinned portable Web VM shipped with the CLI."""
import argparse
import gzip
import hashlib
from pathlib import Path
import tarfile
from urllib.request import urlopen
from io import BytesIO

ROOT = Path(__file__).resolve().parents[1]
DEST = ROOT / "crates/cli/web/vendor"
NAME = "luau-web-1.5.1.tgz"
SHA = "4be7763e4c96039b3f4638554f65fc1059d3e191b01e2e32932de08bba1b6386"
URL = f"https://registry.npmjs.org/luau-web/-/{NAME}"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path, nargs="?")
    args = parser.parse_args()
    if args.archive:
        blob = args.archive.read_bytes()
    else:
        with urlopen(URL, timeout=60) as response:
            blob = response.read(1_500_000)
    if hashlib.sha256(blob).hexdigest() != SHA:
        raise ValueError("Unexpected Luau Web archive")
    with tarfile.open(fileobj=BytesIO(blob), mode="r:gz") as tar:
        def get(name):
            return tar.extractfile("package/" + name).read().decode()
        wasm = get("src/lib/Luau.Web.Asyncify.js")
        facade = get("src/index.js")
        license_text = get("LICENSE")

    # The Emscripten web loader already handles dedicated workers. Restrict
    # execution to them. The classic worker also works from a file:// Blob.
    guard = ('assert(!ENVIRONMENT_IS_WORKER,"worker environment detected but not enabled at build time '
             '(add `worker` to `-sENVIRONMENT` to enable)");')
    if wasm.count(guard) != 1 or wasm.count("export default Module;") != 1:
        raise ValueError("Review Emscripten loader before updating Luau Web")
    wasm = wasm.replace(guard, 'assert(typeof DedicatedWorkerGlobalScope==="function"'
                        '&&globalThis instanceof DedicatedWorkerGlobalScope,"Dedicated worker required");')
    wasm = wasm.replace("export default Module;", "").replace("import.meta.url", "self.location.href")
    js = wasm + "\nlet InternalLuauWasmModule=Module\n"
    js += facade[facade.index("var Luau = {"):facade.rindex("export {")]
    DEST.mkdir(parents=True, exist_ok=True)
    with (DEST / "luau-web.js.gz").open("wb") as output:
        with gzip.GzipFile(filename="", mode="wb", fileobj=output, mtime=0) as gz:
            gz.write(js.encode())
    (DEST / "LICENSE.txt").write_text(
        "Luau Web 1.5.1 · https://github.com/xNasuni/luau-web\n"
        "Louvre UI packages the Asyncify module for a dedicated worker.\n\n" + license_text
        + "\n\nLuau · https://github.com/luau-lang/luau\n\n"
        + (ROOT / "site/_docs/lab/LUAU-LICENSE.txt").read_text(encoding="utf-8"),
        encoding="utf-8")


if __name__ == "__main__":
    main()
