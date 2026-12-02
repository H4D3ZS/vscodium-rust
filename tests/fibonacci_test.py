import pytest


def test_edge_cases():
    assert fibonacci(0) == 0
    assert fibonacci(1) == 1
    with pytest.raises(ValueError):
        fibonacci(-1)

