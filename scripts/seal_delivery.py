#!/usr/bin/env python3
"""Seal an explicit set of sibling files; no modeling tools or dependencies."""
import argparse
from collections.abc import Mapping
from contextlib import ExitStack
import hashlib
import os
from pathlib import Path
import stat
import sys


def basename(value):
    if (not value or value in ('.', '..') or any(c in value for c in '/\\\r\n\0')
            or not value.isprintable()):
        raise ValueError(f'Expected a printable sibling basename: {value!r}')
    return value


def identity(info):
    return info.st_dev, info.st_ino


def snapshot(info):
    return (identity(info), info.st_size, info.st_mtime_ns, info.st_ctime_ns,
            info.st_mode, info.st_nlink)


def checked(fd, path):
    info = os.fstat(fd)
    named = path.lstat()
    if (not stat.S_ISREG(info.st_mode) or info.st_nlink != 1
            or snapshot(info) != snapshot(named)):
        raise ValueError(f'Not an unchanged, unshared regular file: {path.name}')
    return info


def open_regular(stack, path):
    before = path.lstat()
    if not stat.S_ISREG(before.st_mode) or before.st_nlink != 1:
        raise ValueError(f'Not an unshared regular file: {path.name}')
    flags = os.O_RDONLY | getattr(os, 'O_NOFOLLOW', 0) | getattr(os, 'O_NONBLOCK', 0)
    fd = os.open(path, flags)
    stack.callback(os.close, fd)
    if snapshot(checked(fd, path)) != snapshot(before):
        raise ValueError(f'File changed while opening: {path.name}')
    return fd


def digest(fd, path):
    before = checked(fd, path)
    os.lseek(fd, 0, os.SEEK_SET)
    result = hashlib.sha256()
    while True:
        block = os.read(fd, 1024 * 1024)
        if not block:
            break
        result.update(block)
    if snapshot(checked(fd, path)) != snapshot(before):
        raise ValueError(f'File changed while hashing: {path.name}')
    return result.hexdigest()


def manifest_bytes(files):
    return ''.join(f'{value}  {path.name}\n' for path, _, _, value in files).encode('utf-8')


def read_all(fd):
    os.lseek(fd, 0, os.SEEK_SET)
    chunks = []
    while True:
        chunk = os.read(fd, 1024 * 1024)
        if not chunk:
            return b''.join(chunks)
        chunks.append(chunk)


def readonly(fd, path):
    if checked(fd, path).st_mode & 0o222:
        raise ValueError(f'File has write permission bits: {path.name}')


def seal(directory, names, manifest, verify=False, expected_hashes=None):
    names = sorted(basename(name) for name in names)
    basename(manifest)
    if len(names) != len(set(names)) or manifest in names:
        raise ValueError('File names must be unique and exclude the manifest')
    if expected_hashes is not None:
        if (not isinstance(expected_hashes, Mapping) or set(expected_hashes) != set(names)
                or any(type(value) is not str or len(value) != 64 or
                       any(character not in '0123456789abcdef' for character in value)
                       for value in expected_hashes.values())):
            raise ValueError('expected_hashes must map exactly the explicit file names to lowercase SHA-256 digests')
        expected_hashes = dict(expected_hashes)
    directory = Path(directory).resolve(strict=True)
    if not directory.is_dir():
        raise ValueError('Expected a directory')
    manifest_path = directory / manifest
    with ExitStack() as stack:
        files = []
        identities = set()
        for name in names:
            path = directory / name
            fd = open_regular(stack, path)
            info = checked(fd, path)
            key = identity(info)
            if key in identities:
                raise ValueError(f'File names alias the same file: {path.name}')
            identities.add(key)
            files.append((path, fd, stat.S_IMODE(info.st_mode), digest(fd, path)))
        if expected_hashes is not None:
            for path, _, _, value in files:
                if value != expected_hashes[path.name]:
                    raise ValueError(f'File differs from checked evidence: {path.name}: '
                                     f'expected {expected_hashes[path.name]}, actual {value}')
        expected = manifest_bytes(files)
        if verify:
            fd = open_regular(stack, manifest_path)
            before = checked(fd, manifest_path)
            # A valid manifest has exactly the expected size; do not read arbitrary input.
            if before.st_size != len(expected) or read_all(fd) != expected:
                raise ValueError('Manifest does not match the explicit file list and hashes')
            if snapshot(checked(fd, manifest_path)) != snapshot(before):
                raise ValueError('Manifest changed while reading')
            for path, source, _, value in files:
                readonly(source, path)
                if digest(source, path) != value:
                    raise ValueError(f'File changed during verification: {path.name}')
            readonly(fd, manifest_path)
            return
        if not hasattr(os, 'fchmod'):
            raise ValueError('Safe sealing requires descriptor-based chmod on this platform')
        if os.path.lexists(manifest_path):
            raise FileExistsError(f'Manifest already exists: {manifest_path}')
        changed = []
        created = None
        try:
            for path, fd, mode, value in files:
                if digest(fd, path) != value:
                    raise ValueError(f'File changed before sealing: {path.name}')
                # Register first: even an interrupted chmod must be eligible for rollback.
                changed.append((path, fd, mode))
                os.fchmod(fd, mode & ~0o222)
                readonly(fd, path)
            fd = os.open(manifest_path, os.O_CREAT | os.O_EXCL | os.O_RDWR, 0o600)
            stack.callback(os.close, fd)
            created = fd
            pending = memoryview(expected)
            while pending:
                written = os.write(fd, pending)
                if written <= 0:
                    raise OSError('Manifest write made no progress')
                pending = pending[written:]
            os.fsync(fd)
            checked(fd, manifest_path)
            os.fchmod(fd, 0o444)
            for path, source, _, value in files:
                readonly(source, path)
                if digest(source, path) != value:
                    raise ValueError(f'File changed during sealing: {path.name}')
            readonly(fd, manifest_path)
            if digest(fd, manifest_path) != hashlib.sha256(expected).hexdigest():
                raise ValueError('Manifest changed during sealing')
        except BaseException as failure:
            errors = []
            if created is not None:
                try:
                    # Never remove an observed replacement. Exclusive directory access
                    # is still required across this check and unlink (see the guide).
                    if identity(manifest_path.lstat()) == identity(os.fstat(created)):
                        manifest_path.unlink()
                except FileNotFoundError:
                    pass
                except OSError as error:
                    errors.append(str(error))
            for path, fd, mode in reversed(changed):
                try:
                    info = checked(fd, path)
                    if stat.S_IMODE(info.st_mode) == (mode & ~0o222):
                        os.fchmod(fd, mode)
                except (OSError, ValueError) as error:
                    errors.append(f'{path.name}: {error}')
            if errors:
                raise RuntimeError(f'{failure}; rollback incomplete: {"; ".join(errors)}') from failure
            raise


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--directory', default='.', help='directory containing the sibling files')
    parser.add_argument('--manifest', default='SHA256SUMS', help='new manifest basename')
    parser.add_argument('--verify', action='store_true', help='check an existing seal without writing')
    parser.add_argument('files', nargs='+', metavar='BASENAME')
    args = parser.parse_args()
    try:
        seal(args.directory, args.files, args.manifest, args.verify)
    except (OSError, ValueError, RuntimeError) as error:
        print(f'seal_delivery: {error}', file=sys.stderr)
        return 1
    print(f'{"Verified" if args.verify else "Sealed"} {len(args.files)} files: {args.manifest}')
    return 0


if __name__ == '__main__':
    sys.exit(main())
