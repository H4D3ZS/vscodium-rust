# Implementation Plan

## Goal
Build a small, self-contained Python package that computes the Fibonacci sequence with memoization and exposes it through a tiny HTTP server (FastAPI) so results can be fetched over the network. Keep dependencies minimal: `fastapi`, `uvicorn`. No external data or model downloads needed for this task.

## Steps
1. Create project directory structure (`src/` package, tests).
2. Implement memoized Fibonacci logic in pure Python (no heavy libraries) with unit tests covering edge cases and performance sanity checks.
3. Add a FastAPI app exposing `/fibonacci/{n}` endpoints for synchronous results and optional streaming responses via `StreamingResponse`.
4. Write integration tests that start the server, hit the endpoint, assert correctness against known values, and check response headers/status codes.
5. Run linting (e.g., ruff) if available; fix any issues found.

## Acceptance Criteria
- Fibonacci logic is correct for n = 0..20 with memoization caching repeated computations.
- HTTP server starts on port 8765 and serves `/fibonacci/{n}` correctly, including error handling for invalid input (negative numbers or non-integers).
- Unit tests pass; integration tests verify the full request/response lifecycle end-to-end.