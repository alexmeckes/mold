"""Compatibility alias for :mod:`mold.drawings`."""
import sys
import mold.drawings as _impl

sys.modules[__name__] = _impl
