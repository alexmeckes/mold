"""Compatibility alias for :mod:`mold.review`."""
import sys
import mold.review as _impl

sys.modules[__name__] = _impl
