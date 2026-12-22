"""Quarantined legacy ``mesh_*`` modules for the Mold Python SDK.

New code should import from :mod:`mold` (or :mod:`geometry_kernel`).
This subpackage keeps the Era-1 ``mesh_*`` modules out of global
``site-packages`` while preserving full backward compatibility for
``import mesh`` and repository scripts.
"""
from __future__ import annotations

import importlib
from importlib.abc import Loader, MetaPathFinder
from importlib.machinery import ModuleSpec
from pathlib import Path
import sys
from types import ModuleType

_LEGACY_DIR = Path(__file__).resolve().parent
LEGACY_MODULES: frozenset[str] = frozenset(
    p.stem for p in _LEGACY_DIR.glob("mesh_*.py")
)


class _LegacyAliasLoader(Loader):
    def __init__(self, target_name: str) -> None:
        self._target_name = target_name
        self._saved: tuple[str, str | None, object, ModuleSpec | None] | None = None

    def create_module(self, spec: ModuleSpec) -> ModuleType:
        module = importlib.import_module(self._target_name)
        self._saved = (
            module.__name__,
            module.__package__,
            module.__loader__,
            module.__spec__,
        )
        return module

    def exec_module(self, module: ModuleType) -> None:
        # Restore the target module's canonical metadata overwritten by
        # importlib._bootstrap._init_module_attrs between create_module and exec_module.
        if self._saved is not None:
            name, package, loader, orig_spec = self._saved
            module.__name__ = name
            module.__package__ = package
            module.__loader__ = loader
            module.__spec__ = orig_spec
            self._saved = None


class _LegacyAliasFinder(MetaPathFinder):
    def find_spec(
        self,
        fullname: str,
        path: object = None,
        target: object = None,
    ) -> ModuleSpec | None:
        if fullname in LEGACY_MODULES:
            return ModuleSpec(
                fullname,
                _LegacyAliasLoader(f"{__name__}.{fullname}"),
            )
        return None


_FINDER = _LegacyAliasFinder()


def install_legacy_aliases() -> None:
    """Register lazy top-level ``mesh_*`` import aliases pointing to ``mold._legacy``.

    Aliases resolve to the exact same module object in ``sys.modules`` without
    eagerly importing any optional dependencies (such as ``numpy`` or ``Pillow``).
    """
    if _FINDER not in sys.meta_path:
        sys.meta_path.append(_FINDER)


__all__ = ["LEGACY_MODULES", "install_legacy_aliases"]
