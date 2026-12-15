from __future__ import annotations

import uuid
from dataclasses import dataclass

import redis.asyncio as redis

_KEY_PREFIX = "antrian:{tv-video}:"
_LEASE_TTL_SECONDS = 30
_MAX_CONCURRENT_DOWNLOADS = 10

_PLAYBACK_LEASE_SCRIPT = """
local lease_key = KEYS[1]
local queue_key = KEYS[2]
local sequence_key = KEYS[3]
local heartbeat_key = KEYS[4]
local member = ARGV[1]
local ttl = tonumber(ARGV[2])
local action = ARGV[3]
local heartbeat_prefix = ARGV[4]
local max_slots = tonumber(ARGV[5]) or 10
local now = tonumber(redis.call("TIME")[1])

if redis.call("TYPE", lease_key)["ok"] == "string" then
    redis.call("DEL", lease_key)
end

redis.call("ZREMRANGEBYSCORE", lease_key, "-inf", now)

local function promote_next()
    while redis.call("ZCARD", lease_key) < max_slots do
        local candidates = redis.call("ZRANGE", queue_key, 0, 0)
        if #candidates == 0 then
            return
        end
        local candidate = candidates[1]
        redis.call("ZREM", queue_key, candidate)
        if redis.call("EXISTS", heartbeat_prefix .. candidate) == 1 then
            redis.call("ZADD", lease_key, now + ttl, candidate)
        end
    end
end

if action == "release" then
    redis.call("ZREM", lease_key, member)
    redis.call("ZREM", queue_key, member)
    redis.call("DEL", heartbeat_key)
    promote_next()
    return {0, 0}
end

redis.call("SET", heartbeat_key, "1", "EX", ttl)
if redis.call("ZSCORE", lease_key, member) then
    redis.call("ZADD", lease_key, now + ttl, member)
    redis.call("ZREM", queue_key, member)
    return {1, 0}
end

if not redis.call("ZSCORE", queue_key, member) then
    local sequence = redis.call("INCR", sequence_key)
    redis.call("ZADD", queue_key, "NX", sequence, member)
end
promote_next()

if redis.call("ZSCORE", lease_key, member) then
    return {1, 0}
end
local rank = redis.call("ZRANK", queue_key, member)
return {0, (rank or 0) + 1}
"""


@dataclass(frozen=True)
class VideoPlaybackLease:
    granted: bool
    position: int


async def update_video_playback_lease(
    redis_client: redis.Redis,
    *,
    user_id: uuid.UUID,
    client_id: uuid.UUID,
    release: bool = False,
) -> VideoPlaybackLease:
    member = f"{user_id}:{client_id}"
    heartbeat_prefix = f"{_KEY_PREFIX}heartbeat:"
    result = await redis_client.eval(
        _PLAYBACK_LEASE_SCRIPT,
        4,
        f"{_KEY_PREFIX}lease",
        f"{_KEY_PREFIX}queue",
        f"{_KEY_PREFIX}sequence",
        f"{heartbeat_prefix}{member}",
        member,
        _LEASE_TTL_SECONDS,
        "release" if release else "acquire",
        heartbeat_prefix,
        _MAX_CONCURRENT_DOWNLOADS,
    )
    return VideoPlaybackLease(granted=bool(int(result[0])), position=int(result[1]))
