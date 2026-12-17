use chrono::{Duration, Utc};
use serde_json::Value;
use uuid::Uuid;

use crate::{error::AppError, models::JobRow, state::AppState, util::now};

pub async fn enqueue_job(
    state: &AppState,
    job_type: &str,
    payload: Value,
    branch_id: Uuid,
    unique_key: Option<&str>,
    delay_seconds: i64,
    max_attempts: i32,
) -> Result<JobRow, AppError> {
    if let Some(key) = unique_key {
        let existing = sqlx::query_as::<_, JobRow>(
            "SELECT * FROM jobs WHERE branch_id = $1 AND unique_key = $2",
        )
        .bind(branch_id)
        .bind(key)
        .fetch_optional(&state.pool)
        .await?;
        if let Some(job) = existing {
            return Ok(job);
        }
    }
    let id = Uuid::new_v4();
    let available_at = now() + Duration::seconds(delay_seconds);
    let insert = sqlx::query_as::<_, JobRow>(
        "INSERT INTO jobs (id, branch_id, job_type, payload, status, attempts, max_attempts, available_at, unique_key, created_at)
         VALUES ($1,$2,$3,$4,'pending',0,$5,$6,$7,$8) RETURNING *",
    )
    .bind(id)
    .bind(branch_id)
    .bind(job_type)
    .bind(&payload)
    .bind(max_attempts)
    .bind(available_at)
    .bind(unique_key)
    .bind(now())
    .fetch_one(&state.pool)
    .await;
    match insert {
        Ok(job) => Ok(job),
        Err(err) => {
            if let Some(key) = unique_key {
                if let Some(job) = sqlx::query_as::<_, JobRow>(
                    "SELECT * FROM jobs WHERE branch_id = $1 AND unique_key = $2",
                )
                .bind(branch_id)
                .bind(key)
                .fetch_optional(&state.pool)
                .await?
                {
                    return Ok(job);
                }
            }
            Err(err.into())
        }
    }
    .map(|job| {
        state.work_notify.notify_one();
        job
    })
}

pub async fn enqueue_realtime_event(
    state: &AppState,
    channel: &str,
    event: &str,
    data: Value,
) {
    state.ws.broadcast(channel, event, data).await;
}

pub async fn enqueue_branch_counter_updates(state: &AppState, branch_id: Uuid, data: Value) {
    let ids: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM counters WHERE branch_id = $1 AND active = TRUE",
    )
    .bind(branch_id)
    .fetch_all(&state.pool)
    .await
    .unwrap_or_default();
    for counter_id in ids {
        enqueue_realtime_event(
            state,
            &format!("counter.{counter_id}"),
            "counter.updated",
            data.clone(),
        )
        .await;
    }
}

pub async fn retry_failed_job(state: &AppState, job_id: Uuid) -> Result<JobRow, AppError> {
    let job = sqlx::query_as::<_, JobRow>("SELECT * FROM jobs WHERE id = $1 FOR UPDATE")
        .bind(job_id)
        .fetch_optional(&state.pool)
        .await?
        .ok_or_else(|| AppError::not_found("Job tidak ditemukan"))?;
    if job.status != "failed" {
        return Err(AppError::conflict("Hanya job gagal yang dapat diulang"));
    }
    let updated = sqlx::query_as::<_, JobRow>(
        "UPDATE jobs SET status = 'pending', attempts = 0, available_at = $2, started_at = NULL, completed_at = NULL, last_error = NULL WHERE id = $1 RETURNING *",
    )
    .bind(job_id)
    .bind(now())
    .fetch_one(&state.pool)
    .await?;
    state.work_notify.notify_one();
    Ok(updated)
}

pub async fn complete_job(state: &AppState, job_id: Uuid) -> Result<(), AppError> {
    sqlx::query("UPDATE jobs SET status = 'done', completed_at = $2, last_error = NULL WHERE id = $1")
        .bind(job_id)
        .bind(now())
        .execute(&state.pool)
        .await?;
    Ok(())
}

pub async fn fail_job(state: &AppState, job: &JobRow, error: &str) -> Result<(), AppError> {
    let trimmed: String = error.chars().take(4000).collect();
    if job.attempts >= job.max_attempts {
        sqlx::query("UPDATE jobs SET status = 'failed', last_error = $2, completed_at = $3 WHERE id = $1")
            .bind(job.id)
            .bind(&trimmed)
            .bind(now())
            .execute(&state.pool)
            .await?;
    } else {
        let delay = std::cmp::min(300, 1i64 << (job.attempts + 1).min(10));
        let available_at = Utc::now() + Duration::seconds(delay);
        sqlx::query("UPDATE jobs SET status = 'pending', last_error = $2, available_at = $3 WHERE id = $1")
            .bind(job.id)
            .bind(&trimmed)
            .bind(available_at)
            .execute(&state.pool)
            .await?;
    }
    Ok(())
}
