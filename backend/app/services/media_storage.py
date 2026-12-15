from pathlib import Path

from ..config import get_settings


def media_directory() -> Path:
    settings = get_settings()
    path = Path(settings.media_dir) if settings.media_dir else Path(__file__).resolve().parents[1] / "var" / "media"
    path.mkdir(parents=True, exist_ok=True)
    return path.resolve()
