#!/usr/bin/env python3
"""Writes THIRD_PARTY_LICENSES.txt: the licence of every Go module the helper is built from, as the
module cache holds it (run a helper build first, so the cache has them). Run again after changing go.mod."""
import os, re, subprocess, sys

here = os.path.dirname(os.path.abspath(__file__))
cache = subprocess.run(["go", "env", "GOMODCACHE"], capture_output=True, text=True, check=True).stdout.strip()
out, missing = [], []
for path, version in re.findall(r"^\t(\S+) (\S+)", open(os.path.join(here, "go.mod")).read(), re.M):
    folder = os.path.join(cache, re.sub(r"[A-Z]", lambda c: "!" + c.group(0).lower(), path) + "@" + version)
    names = sorted(n for n in os.listdir(folder) if re.match(r"(LICEN[CS]E|COPYING)", n, re.I)) if os.path.isdir(folder) else []
    if not names:
        missing.append(f"{path} {version}")
        continue
    text = open(os.path.join(folder, names[0]), errors="replace").read().strip()
    out.append(f"{'=' * 78}\n{path} {version}\n{'=' * 78}\n\n{text}\n")
open(os.path.join(here, "THIRD_PARTY_LICENSES.txt"), "w").write(
    "Licences of the Go modules in sidelight-tailnet (the helper for refresh from anywhere).\n\n" + "\n".join(out))
if missing:
    print("not in the module cache (not used by the builds made so far):\n  " + "\n  ".join(missing), file=sys.stderr)
