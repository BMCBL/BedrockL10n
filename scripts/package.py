"""Build a deterministic archive of the compiled component + plugin + notices.

Only explicit release files and Cargo package license notices may enter this ZIP.
No generated fixtures, user resources, credentials or approvals are packaged.
"""
from pathlib import Path
from tempfile import NamedTemporaryFile
import hashlib
import json
import os
import re
import subprocess
import struct
import sys
import tomllib
import zipfile

root = Path(__file__).resolve().parents[1]
dll = root / "target/release/bedrock_l10n_native.dll"
wasm = root / "target/wasm32-wasip2/release/bedrock_l10n_plugin.wasm"

def sha(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()

version = tomllib.loads((root / "plugin/Cargo.toml").read_text(encoding="utf-8"))["package"]["version"]
assert re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", version), version
if os.environ.get("GITHUB_REF_TYPE") == "tag":
    assert os.environ["GITHUB_REF_NAME"] == f"v{version}", "Git tag must match plugin version"
native_bytes = dll.read_bytes()
wasm_bytes = wasm.read_bytes()
icon_path = "assets/icon.png"
icon_bytes = (root / icon_path).read_bytes()
# PNG signature and IHDR: exact 256px square, 8-bit RGBA.
assert icon_bytes[:16] == b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR"
assert struct.unpack(">IIBB", icon_bytes[16:26]) == (256, 256, 8, 6)
assert len(sys.argv) == 2 and sha(native_bytes) == sys.argv[1]
assert wasm_bytes[:8] == b"\x00asm\x0d\x00\x01\x00"
filename = f"bedrock-l10n-{version}-windows-x86_64.bmcblx"
out = root / "dist" / filename
out.parent.mkdir(exist_ok=True)
meta = f"""schema_version = 1
id = "bedrock-l10n"
name = "资源翻译"
version = "{version}"
api_version = "1.0.0"
entry = "plugin.wasm"
description = "离线校对基岩版地图与资源包，按需使用模型翻译并导出新副本。"
authors = ["BMCBL"]
license = "GPL-3.0-only"
load_order = "startup"
tags = ["world", "translation"]
readme = "README.md"
icon = "{icon_path}"
package_hash = "sha256:{sha(wasm_bytes)}"
capabilities = ["ui.page"]

[workspaces.localize]
multiline_inputs = ["val:"]
centered_when_empty = false
stacked_table = true
table_columns = [
  {{ title = "原文" }},
  {{ title = "译文" }},
  {{ title = "状态", width = 76 }},
]
"""

def notices() -> dict[str, bytes]:
    """Collect declared license files from the locked, platform-filtered metadata."""
    packages = {}
    for platform in ("x86_64-pc-windows-msvc", "wasm32-wasip2"):
        args = ["cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", platform]
        if os.environ.get("BEDROCK_L10N_OFFLINE") == "1":
            args.append("--offline")
        metadata = json.loads(subprocess.check_output(args, cwd=root, encoding="utf-8"))
        for pkg in metadata["packages"]:
            if pkg["source"] and pkg["source"].startswith("registry+"):
                packages[(pkg["name"], pkg["version"])] = pkg
            elif pkg["source"]:
                raise RuntimeError(f"unreviewed external source: {pkg['name']}: {pkg['source']}")
    content = {}
    index = ["# Bundled dependency license notices", "", "Cargo.lock governs the exact release dependencies.", "",
             "The following conservative union includes Windows and WASM/platform build dependencies.", ""]
    for (name, ver), pkg in sorted(packages.items()):
        assert re.fullmatch(r"[a-zA-Z0-9_-]+", name) and re.fullmatch(r"[a-zA-Z0-9.+_-]+", ver)
        folder = Path(pkg["manifest_path"]).resolve().parent
        files = {p.resolve() for p in folder.iterdir() if p.is_file() and
                 p.name.upper().startswith(("LICENSE", "COPYING", "NOTICE", "COPYRIGHT", "UNLICENSE"))}
        if pkg.get("license_file"):
            file = (folder / pkg["license_file"]).resolve()
            if file.is_file():
                files.add(file)
        if not files:
            raise RuntimeError(f"missing license notice for {name} {ver}")
        sub = f"licenses/registry/{name}-{ver}"
        index.append(f"- {name} {ver}: {pkg['license'] or 'see included license file'} ({sub}/)")
        for file in sorted(files):
            assert folder in file.parents, f"license path escapes crate: {name}"
            art = f"{sub}/{file.relative_to(folder).as_posix()}"
            content[art] = file.read_bytes()
    vendor = [
        "vendor/BMCBL-NOTICE.md", "vendor/SOURCES.json", "vendor/worldport-ffi-LICENSE-MIT",
        "vendor/bedrock-leveldb/LICENSE-MIT", "vendor/bedrock-leveldb/LICENSE-APACHE",
        "vendor/bedrock-nbt/LICENSE-MIT", "vendor/bedrock-nbt/LICENSE-APACHE",
    ]
    for path in vendor:
        content[f"licenses/{path}"] = (root / path).read_bytes()
    content["licenses/INDEX.md"] = ("\n".join(index) + "\n").encode("utf-8")
    return content

def write_entry(z: zipfile.ZipFile, name: str, data: bytes) -> None:
    info = zipfile.ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
    info.create_system = 3
    info.external_attr = 0o100644 << 16
    z.writestr(info, data, compress_type=zipfile.ZIP_DEFLATED, compresslevel=6)

entries = {
    "plugin.toml": meta.encode("utf-8"), "plugin.wasm": wasm_bytes,
    "native/windows-x86_64/module.dll": native_bytes,
    icon_path: icon_bytes,
    **{n: (root / n).read_bytes() for n in ("README.md", "NOTICE.md", "LICENSE")},
    **notices(),
}
with NamedTemporaryFile(dir=out.parent, delete=False) as f:
    tmp = Path(f.name)
try:
    with zipfile.ZipFile(tmp, "w") as z:
        for name, data in sorted(entries.items()):
            write_entry(z, name, data)
    with zipfile.ZipFile(tmp) as z:
        assert z.testzip() is None and set(z.namelist()) == set(entries)
        assert sha(z.read("native/windows-x86_64/module.dll")) == sys.argv[1]
        manifest = tomllib.loads(z.read("plugin.toml").decode("utf-8"))
        assert sha(z.read("plugin.wasm")) == manifest["package_hash"].removeprefix("sha256:")
        assert manifest["icon"] == icon_path and z.read(manifest["icon"]) == icon_bytes
    tmp.replace(out)
finally:
    tmp.unlink(missing_ok=True)
digest = sha(out.read_bytes())
(out.parent / (filename + ".sha256")).write_text(f"{digest}  {filename}\n", encoding="ascii", newline="\n")
print(f"{out} ({out.stat().st_size:,} bytes) SHA256 {digest}")
