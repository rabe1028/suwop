"""Identify executions copied into a later GitHub Actions run attempt."""

from datetime import datetime


def carried_job(job):
    """GitHub can copy old executions into a new attempt with a new job ID."""
    if job["status"] != "completed" or not job["started_at"] or not job["completed_at"]:
        return False
    created, started, finished = (
        datetime.fromisoformat(job[field]) for field in ("created_at", "started_at", "completed_at")
    )
    return started < created and finished <= created
