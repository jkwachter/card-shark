"""What a benchmark of nothing takes: this much of every other figure is the tool itself."""


def test_nothing(benchmark):
    benchmark.pedantic(lambda: None, rounds=1000, iterations=1)
