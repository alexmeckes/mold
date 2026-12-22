"""Compatibility alias for :mod:`mold.checks`."""
import sys
import mold.checks as _impl

sys.modules[__name__] = _impl
