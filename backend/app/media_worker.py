import asyncio

from .services.media_transcoder import run_media_worker

if __name__ == "__main__":
    asyncio.run(run_media_worker())
