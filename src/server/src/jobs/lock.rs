//! One run of a job at a time, across processes: a Postgres advisory lock
//! per job name, held for the whole run by the scheduler or a `sync-*`
//! command. Unlike the "running" mark in `scheduler_job_status`, the lock
//! cannot go stale: Postgres drops it when the holder's connection closes,
//! also when the process is killed.

use std::time::Duration;

use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection, PgPool};

/// The connection is taken out of the pool. In the pool it would keep the
/// session, and so the lock, after a run that panicked or was cancelled,
/// and every later run would find the job "already running".
pub struct JobLock(PgConnection);

/// Advisory lock id of a job.
pub fn key(job: &str) -> i64 {
    let digest = Sha256::digest(format!("scheduler-job:{job}"));
    i64::from_be_bytes(digest[..8].try_into().expect("8 bytes"))
}

impl JobLock {
    /// Take the job's lock, or None while another run holds it.
    pub async fn acquire(db: &PgPool, job: &str) -> sqlx::Result<Option<JobLock>> {
        let mut conn = db.acquire().await?.detach();
        let (locked,): (bool,) = sqlx::query_as("SELECT pg_try_advisory_lock($1)").bind(key(job)).fetch_one(&mut conn).await?;
        Ok(locked.then_some(JobLock(conn)))
    }

    /// Close the connection, which releases the lock. Dropping the lock does
    /// the same a moment later; this waits for the goodbye message.
    pub async fn release(self) {
        let _ = tokio::time::timeout(Duration::from_secs(5), self.0.close()).await;
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_job_has_its_own_key() {
        let mut keys: Vec<i64> = crate::jobs::scheduler::JOBS.iter().map(|j| super::key(j.name)).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), crate::jobs::scheduler::JOBS.len());
    }
}
