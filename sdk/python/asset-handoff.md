# Seal an asset handoff

Finish saving and checking your asset, then stop every process that might change
its delivery files. Use the standard-library CLI from the repository root:

```sh
python3 scripts/seal_delivery.py --directory artifacts/local/my-handoff \
  source.model export.asset build.py receipt.json session.log
python3 scripts/seal_delivery.py --verify --directory artifacts/local/my-handoff \
  source.model export.asset build.py receipt.json session.log
```

Supply the actual sibling basenames you intend to deliver. The file types and
names above are placeholders: include native sources, exports, scripts, receipts
or logs as needed. The directory must already exist. There is no recursive scan;
unlisted files are untouched. `--directory` defaults to `.` and `--manifest`
defaults to `SHA256SUMS`. Use `--` before filenames that start with a dash.

Sealing hashes the exact bytes with SHA-256, clears all write permission bits on
listed files, and creates a read-only manifest with sorted `hash  basename` lines
in UTF-8. It preserves other file permission bits. It refuses an existing manifest,
duplicate names, paths, symlinks, nonregular files and files with multiple hard
links. It requires descriptor-based chmod support (for example macOS or Linux);
unsupported platforms fail before changing permissions. Copy shared files into a
private delivery directory first.

`--verify` is read-only and repeatable. Supply the same explicit file list; argument
order does not matter. It checks exact manifest membership and bytes, file hashes,
regular-file and single-link status, and absence of write permission bits on files
and manifest. Exit status is zero on success and nonzero on rejection. Additional
unlisted files in the directory do not affect verification.

Keep exclusive access to the directory and its ancestors during either command.
Descriptors and identity/stat checks catch observed replacements and changes;
errors restore changed permissions where the original, unshared file still has
its expected sealed mode, and remove this attempt's manifest only when its identity
still matches. Rollback failures are reported. This is not an atomic filesystem
transaction: the standard library cannot prevent another writer from creating a
hard link, modifying an open file, or replacing a name between an identity check
and unlink. Do not use it as protection against hostile concurrent writers. A
read-only mode is a handoff convention, not immutable storage or authentication.

The manifest attests to bytes and permissions only. It makes no claim about asset
quality, native editability, export equivalence, geometry, rendering or an engine.
Keep those checks and their receipts alongside the files when required.
