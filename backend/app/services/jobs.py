import uuid
from datetime import timedelta
from typing import Any

import redis.asyncio as redis
from sqlalchemy import select
from sqlalchemy.exc import IntegrityError
from sqlalchemy.ext.asyncio import AsyncSession

from ..models import Counter, Job, JobStatus
from ..state_machine import utcnow
from .realtime import hub

JOB_STREAM = "antrian:jobs"
JOB_GROUP = "antrian-workers"


async def enqueue_job(
    db: AsyncSession,
    job_type: str,
    payload: dict[str, Any],
    *,
    branch_id: uuid.UUID,
    unique_key: str | None = None,
    delay_seconds: int = 0,
    max_attempts: int = 5,
) -> Job:
    if unique_key:
        result = await db.execute(select(Job).where(Job.branch_id == branch_id, Job.unique_key == unique_key))
        existing = result.scalar_one_or_none()
        if existing:
            return existing
    job = Job(
        branch_id=branch_id,
        job_type=job_type,
        payload=payload,
        status=JobStatus.PENDING,
        max_attempts=max_attempts,
        available_at=utcnow() + timedelta(seconds=delay_seconds),
        unique_key=unique_key,
    )
    try:
        async with db.begin_nested():
            db.add(job)
            await db.flush()
    except IntegrityError:
        if not unique_key:
            raise
        result = await db.execute(select(Job).where(Job.branch_id == branch_id, Job.unique_key == unique_key))
        existing = result.scalar_one_or_none()
        if existing:
            return existing
        raise
    return job


async def claim_next_job(db: AsyncSession) -> Job | None:
    result = await db.execute(
        select(Job)
        .where(Job.status == JobStatus.PENDING, Job.available_at <= utcnow())
        .order_by(Job.available_at, Job.created_at)
        .with_for_update(skip_locked=True)
        .limit(1)
    )
    job = result.scalar_one_or_none()
    if job:
        job.status = JobStatus.PROCESSING
        job.attempts += 1
        job.started_at = utcnow()
        await db.commit()
    return job


async def dispatch_pending_jobs(db: AsyncSession, client: redis.Redis, *, limit: int = 20) -> int:
    result = await db.execute(
        select(Job)
        .where(Job.status == JobStatus.PENDING, Job.available_at <= utcnow())
        .order_by(Job.available_at, Job.created_at)
        .with_for_update(skip_locked=True)
        .limit(limit)
    )
    jobs = result.scalars().all()
    if not jobs:
        return 0
    for job in jobs:
        await client.xadd(JOB_STREAM, {"job_id": str(job.id)})
        job.status = JobStatus.QUEUED
        job.started_at = utcnow()
    await db.commit()
    return len(jobs)


async def claim_stream_job(db: AsyncSession, job_id: str) -> Job | None:
    result = await db.execute(select(Job).where(Job.id == uuid.UUID(job_id)).with_for_update())
    job = result.scalar_one_or_none()
    if not job or job.status != JobStatus.QUEUED:
        return None
    job.status = JobStatus.PROCESSING
    job.attempts += 1
    job.started_at = utcnow()
    await db.commit()
    return job


async def enqueue_realtime_event(
    db: AsyncSession,
    channel: str,
    event: str,
    data: dict[str, Any],
    *,
    branch_id: uuid.UUID,
) -> Job | None:
    if hub.redis is not None:
        db.info.setdefault("_realtime_events", []).append((channel, event, data))
        return None
    return await enqueue_job(
        db,
        "realtime.publish",
        {"channel": channel, "event": event, "data": data},
        branch_id=branch_id,
        max_attempts=10,
    )


async def enqueue_branch_counter_updates(
    db: AsyncSession,
    branch_id: uuid.UUID,
    data: dict[str, Any],
) -> None:
    result = await db.execute(
        select(Counter.id).where(Counter.branch_id == branch_id, Counter.active.is_(True))
    )
    for counter_id in result.scalars():
        await enqueue_realtime_event(
            db,
            f"counter.{counter_id}",
            "counter.updated",
            data,
            branch_id=branch_id,
        )


async def acknowledge_stream_messages(client: redis.Redis, stream_ids: list[str]) -> None:
    if not stream_ids:
        return
    await client.xack(JOB_STREAM, JOB_GROUP, *stream_ids)
    await client.xdel(JOB_STREAM, *stream_ids)


async def retry_failed_job(db: AsyncSession, job_id: uuid.UUID, *, commit: bool = True) -> Job:
    result = await db.execute(select(Job).where(Job.id == job_id).with_for_update())
    job = result.scalar_one_or_none()
    if not job:
        raise LookupError("Job tidak ditemukan")
    if job.status != JobStatus.FAILED:
        raise ValueError("Hanya job gagal yang dapat diulang")
    job.status = JobStatus.PENDING
    job.attempts = 0
    job.available_at = utcnow()
    job.started_at = None
    job.completed_at = None
    job.last_error = None
    if commit:
        await db.commit()
    return job


async def complete_job(db: AsyncSession, job: Job) -> None:
    job.status = JobStatus.DONE
    job.completed_at = utcnow()
    job.last_error = None
    await db.commit()


async def fail_job(db: AsyncSession, job: Job, error: str) -> None:
    job.last_error = error[:4000]
    if job.attempts >= job.max_attempts:
        job.status = JobStatus.FAILED
        job.completed_at = utcnow()
    else:
        job.status = JobStatus.PENDING
        job.available_at = utcnow() + timedelta(seconds=min(300, 2 ** (job.attempts + 1)))
    await db.commit()
