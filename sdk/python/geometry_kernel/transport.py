"""Compatibility alias for :mod:`mold.transport`."""
import sys
import mold.transport as _impl

sys.modules[__name__] = _impl
