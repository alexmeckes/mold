"""Bounded local reads of ordinary native checkpoints."""
from contextlib import contextmanager
from pathlib import Path
import tempfile

from .mesh_receipt import _stream_regular


# Match mesh-document's native checkpoint limit.
_MAX_BYTES = 64 * 1024 * 1024


def _capture(path, copy_to=None):
    digest, _, identity = _stream_regular(
        path, _MAX_BYTES, context="Native checkpoint (64 MiB limit)", copy_to=copy_to)
    return digest, identity


def fingerprint(path):
    """Return the SHA-256 and filesystem identity of a bounded regular file."""
    return _capture(Path(path).absolute())


@contextmanager
def snapshot(path, *, expected_sha256=None):
    """Yield a private path for load and the original file's fingerprint.

    The kernel reads exactly the bytes hashed here, even if another writer
    replaces the source during load. Recheck the original before returning.
    """
    source = Path(path).absolute()
    with tempfile.TemporaryDirectory(prefix="mesh-native-") as directory:
        private = Path(directory).absolute() / "source.native.json"
        with private.open("xb") as stream:
            captured = _capture(source, stream)
        if expected_sha256 is not None and captured[0] != expected_sha256:
            raise ValueError(f"Source changed since inspection: {source.name}")
        yield private, captured
        if fingerprint(source) != captured:
            raise ValueError(f"Source changed while loading: {source.name}")
