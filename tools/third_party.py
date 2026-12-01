"""Генерує THIRD-PARTY-NOTICES.txt: усі бібліотеки Rust, що потрапляють у hub.exe, їхні ліцензії
та тексти ліцензій (LICENSE*/COPYING*/NOTICE* з вихідних кодів кожного пакета).

Запуск: python tools/third_party.py   (викликається з installer/build.ps1)
"""
import hashlib
import json
import pathlib
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "THIRD-PARTY-NOTICES.txt"
TARGET = "x86_64-pc-windows-msvc"

meta = json.loads(subprocess.check_output(
    ["cargo", "metadata", "--format-version", "1", "--filter-platform", TARGET], cwd=ROOT))
pkgs = {p["id"]: p for p in meta["packages"]}
nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
root = meta["resolve"]["root"]

# лише залежності, що лінкуються в програму (без dev- і build-залежностей)
seen, stack = set(), [root]
while stack:
    cur = stack.pop()
    for d in nodes[cur]["deps"]:
        if any(k["kind"] is None for k in d["dep_kinds"]) and d["pkg"] not in seen:
            seen.add(d["pkg"])
            stack.append(d["pkg"])

by_license, texts = {}, {}
for pid in sorted(seen, key=lambda i: (pkgs[i]["name"], pkgs[i]["version"])):
    p = pkgs[pid]
    lic = p.get("license") or "див. файл ліцензії пакета"
    label = f'{p["name"]} {p["version"]}'
    by_license.setdefault(lic, []).append(label)
    d = pathlib.Path(p["manifest_path"]).parent
    # файли ліцензій у корені пакета + ліцензії вбудованих шрифтів (напр. epaint_default_fonts/fonts/*.txt)
    cands = list(d.iterdir()) + (sorted((d / "fonts").glob("*.txt")) if (d / "fonts").is_dir() else [])
    for f in sorted(cands):
        if f.is_file() and (f.parent.name == "fonts" or f.name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE", "COPYRIGHT"))):
            t = f.read_text(encoding="utf-8", errors="replace").strip()
            h = hashlib.sha1(t.encode()).hexdigest()
            texts.setdefault(h, [t, []])[1].append(f"{label} ({f.name})")
    if p.get("license_file") and not any(label in v[1][0] for v in texts.values()):
        f = d / p["license_file"]
        if f.exists():
            t = f.read_text(encoding="utf-8", errors="replace").strip()
            texts.setdefault(hashlib.sha1(t.encode()).hexdigest(), [t, []])[1].append(label)

lines = [
    "THIRD-PARTY SOFTWARE NOTICES — Хаб (Hub)",
    "Цей продукт містить стороннє програмне забезпечення з відкритим кодом. Нижче — перелік компонентів,",
    "їхні ліцензії та тексти ліцензій, як вимагають їхні автори.",
    "This product includes third-party open-source software listed below with its license terms.",
    "",
    "Не входять до програми, а лише використовуються з Windows під час роботи: шрифти Segoe UI",
    "(Microsoft), бібліотека NVIDIA NVML (nvml.dll з драйвера NVIDIA), служби Windows.",
    "Not distributed with Hub, only used from the system at run time: Segoe UI fonts (Microsoft),",
    "NVIDIA NVML (nvml.dll from the NVIDIA driver), Windows components.",
    "",
    "=" * 78,
    "",
]
for lic in sorted(by_license):
    lines.append(f"[{lic}]")
    lines += [f"  - {x}" for x in by_license[lic]]
    lines.append("")
lines += ["=" * 78, "ТЕКСТИ ЛІЦЕНЗІЙ / LICENSE TEXTS", "=" * 78, ""]
for t, who in sorted(texts.values(), key=lambda v: v[1][0]):
    lines.append("-" * 78)
    lines.append("Застосовується до / Applies to: " + ", ".join(who))
    lines.append("-" * 78)
    lines.append(t)
    lines.append("")

OUT.write_text("\n".join(lines) + "\n", encoding="utf-8")
print(f"{OUT.name}: {len(seen)} пакетів, {len(by_license)} типів ліцензій, {len(texts)} текстів", file=sys.stderr)
