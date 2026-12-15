# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

"""Install the newest conda-forge build of one toolchain into a prefix.

    python mkenv.py PREFIX SPEC...      e.g. mkenv.py /opt/bench-zig zig

Used by setup.sh for the toolchains whose own download sites the cloud
machines cannot reach (ziglang.org, builds.dotnet.microsoft.com). Needs
py-rattler (pip install py-rattler). The machine's virtual packages are
passed to the solver: without them it picks old builds.
"""

import asyncio
import sys

from rattler import VirtualPackage, install, solve


async def main(prefix: str, specs: list[str]) -> None:
    records = await solve(
        sources=["conda-forge"],
        specs=specs,
        virtual_packages=[v.into_generic() for v in VirtualPackage.detect()],
    )
    await install(records, target_prefix=prefix)
    for r in records:
        if r.name.normalized in [s.split()[0].split("=")[0] for s in specs]:
            print(f"{r.name.normalized} {r.version}")


if __name__ == "__main__":
    asyncio.run(main(sys.argv[1], sys.argv[2:]))
