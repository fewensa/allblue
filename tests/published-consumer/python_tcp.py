import asyncio
from hashlib import sha256
from importlib.metadata import distribution
import os
from pathlib import Path

import allblue

pkg = distribution("allblue")
assert pkg.version == os.environ["VERSION"], pkg.version
endpoint = allblue.TcpEndpoint("127.0.0.1", int(os.environ["TCP_PORT"]))

with allblue.open(endpoint) as channel:
    channel.write(b"A")
    assert channel.read_exact(1, timeout=5) == b"B"


async def exchange():
    async with await allblue.open_async(endpoint) as channel:
        await channel.write(b"A")
        assert await channel.read_exact(1, timeout=5) == b"B"


asyncio.run(exchange())
# Identify the bundled library the installed SDK resolved for both calls.
from allblue._loader import native_path
asset = Path(native_path()).resolve()
assert asset.parent == Path(allblue.__file__).resolve().parent / "_libs", asset
print(asset.name, sha256(asset.read_bytes()).hexdigest())
