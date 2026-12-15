"""add background media transcoding state"""

from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op

revision: str = "r27c8e1f4a630"
down_revision: str | None = "q16a5b9c3d24"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None


def upgrade() -> None:
    op.add_column(
        "media_assets",
        sa.Column("transcode_status", sa.String(length=16), server_default="ready", nullable=False),
    )
    op.add_column("media_assets", sa.Column("playback_filename", sa.String(length=48), nullable=True))
    op.add_column("media_assets", sa.Column("transcode_error", sa.String(length=500), nullable=True))


def downgrade() -> None:
    op.drop_column("media_assets", "transcode_error")
    op.drop_column("media_assets", "playback_filename")
    op.drop_column("media_assets", "transcode_status")
