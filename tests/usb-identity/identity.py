import asyncio
import sys
import allblue

def selected():
    devices = allblue.devices(allblue.Transport.USB)
    return [next(d.to_endpoint() for d in devices if tag in d.id)
            for tag in ("&AAA&", "&BBB&")]

def sync():
    a, b = selected()
    for endpoint, receipt in ((a, b"A"), (b, b"B")):
        with allblue.open(endpoint) as channel:
            channel.write(b"S")
            assert channel.read_exact(1) == receipt
        if endpoint == a:
            try:
                with allblue.open(a):
                    raise AssertionError("Stale selector opened")
            except allblue.NotFoundError:
                pass

async def asynchronous():
    a, b = selected()
    for endpoint, receipt in ((a, b"A"), (b, b"B")):
        async with await allblue.open_async(endpoint) as channel:
            await channel.write(b"S")
            assert await channel.read_exact(1) == receipt
        if endpoint == a:
            try:
                async with await allblue.open_async(a):
                    raise AssertionError("Stale selector opened")
            except allblue.NotFoundError:
                pass

if sys.argv[1:] == ["async"]:
    asyncio.run(asynchronous())
else:
    sync()
