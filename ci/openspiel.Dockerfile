# OpenSpiel, only to compare cardshark with it (charter 03, task 9a; P28). Built by
# ci/openspiel.py from files it downloaded and checked before, without a network.
# Never shipped, never part of ci/check.py.
ARG BASE
FROM ${BASE}
COPY . /wheels/
RUN /opt/python/cp311-cp311/bin/python -m venv /opt/openspiel \
    && /opt/openspiel/bin/pip install --no-index --no-deps --find-links /wheels \
        --only-binary :all: --require-hashes -r /wheels/openspiel.txt \
    && rm -r /wheels
ENV PATH=/opt/openspiel/bin:/usr/bin:/bin
ENTRYPOINT []
WORKDIR /cardshark
