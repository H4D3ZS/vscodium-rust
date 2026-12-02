from functools import lru_cache


@lru_cache(maxsize=None)
def fibonacci(n: int) -> int:
    """Return the n-th Fibonacci number (0-indexed)."""
    if n < 0 or not isinstance(n, int):
        raise ValueError("n must be a non-negative integer")
    return _fibonacci_impl(n)


@lru_cache(maxsize=None)
def _fibonacci_impl(n: int) -> int:
    """Recursive implementation with memoization (kept private for clarity)."""
    if n <= 1:
        return n
    return fibonacci(n - 1) + fibonacci(n - 2)


if __name__ == "__main__":
    print(fibonacci(0), fibonacci(1))
