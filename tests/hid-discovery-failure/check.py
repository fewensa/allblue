import asyncio

from allblue_hid import ALLBlueHidDevice


async def check():
    async with ALLBlueHidDevice.discover() as watcher:
        try:
            await asyncio.wait_for(anext(watcher), 3)
        except OSError as error:
            assert str(error) == "HID arrival monitor failed", error
        else:
            raise AssertionError("Expected terminal HID error")


asyncio.run(check())
