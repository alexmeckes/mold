"""Compatibility alias for :mod:`mold.edits`."""
import sys
import mold.edits as _impl

sys.modules[__name__] = _impl
