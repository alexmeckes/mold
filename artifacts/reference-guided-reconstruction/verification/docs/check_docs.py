"""Check changed Markdown local targets and preserve existing heading anchors."""
import json
import re
import subprocess
from pathlib import Path
from urllib.parse import unquote

FILES = ['README.md', 'docs/README.md', 'docs/agent-guide.md', 'docs/implementation-plan.md', 'docs/precise-modeling.md', 'docs/verification-history.md', 'scripts/README.md', 'artifacts/reference-guided-reconstruction/README.md', 'artifacts/reference-guided-reconstruction/verification.md']


def anchors(text):
    result = set(re.findall(r'<a\s+(?:id|name)=["\']([^"\']+)', text))
    counts = {}
    for heading in re.findall(r'^#{1,6}\s+(.+?)\s*#*$', text, re.M):
        value = re.sub(r'[^\w\- ]', '', heading.lower()).replace(' ', '-')
        count = counts.get(value, 0)
        counts[value] = count + 1
        result.add(value + ('-' + str(count) if count else ''))
    return result


def main():
    errors = []
    documents = []
    for name in FILES:
        path = Path(name)
        content = path.read_text()
        old = subprocess.run(['git', 'show', 'HEAD:' + name], capture_output=True, text=True)
        previous = anchors(old.stdout) if old.returncode == 0 else set()
        current = anchors(content)
        removed = sorted(previous - current)
        if removed:
            errors.append(dict(document=name, condition='removed anchors', targets=removed))
        checked = 0
        for target in re.findall(r'\]\(([^)]+)\)', content):
            if '://' in target or target.startswith('mailto:'):
                continue
            local, _, fragment = target.partition('#')
            destination = path.parent / unquote(local) if local else path
            if not destination.exists():
                errors.append(dict(document=name, condition='missing path', target=target))
                continue
            if fragment and destination.is_file() and destination.suffix == '.md':
                if unquote(fragment) not in anchors(destination.read_text()):
                    errors.append(dict(document=name, condition='missing anchor', target=target))
            checked += 1
        documents.append(dict(
            document=name, local_links_checked=checked,
            existing_heading_anchor_count=len(previous),
            preserved_existing_anchors=sorted(previous & current),
            added_anchors=sorted(current - previous), removed_anchors=removed,
            baseline='HEAD' if old.returncode == 0 else 'new document',
        ))
    report = dict(
        status='passed' if not errors else 'failed',
        executor='Python standard library on root host CPU; no Cargo or runtime engine checks',
        baseline_revision=subprocess.check_output(['git', 'rev-parse', 'HEAD'], text=True).strip(),
        checked_documents=documents, document_count=len(documents),
        local_link_count=sum(row['local_links_checked'] for row in documents),
        preserved_existing_anchor_count=sum(len(row['preserved_existing_anchors']) for row in documents),
        errors=errors,
    )
    output = Path(__file__).with_name('result.json')
    output.write_text(json.dumps(report, indent=2) + '\n')
    print(json.dumps({key: report[key] for key in ('status', 'document_count', 'local_link_count', 'preserved_existing_anchor_count', 'errors')}))
    assert not errors


if __name__ == '__main__':
    main()
